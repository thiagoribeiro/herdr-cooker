//! The two records of an execution and how they are kept: `run.json` (what a run is made of) and `step.json` (one attempt
//! of one step, with its status, outcome, proofs and published outputs). Both carry `schema_version`; a record of another
//! version, or one that does not fit, is an error and is never taken for "none". Every change is read-change-write under
//! the run's lock, one durable write, and bumps `rev`.
use super::ids::{lock, Key, Ref};
use super::status::{Cancel, Outcome, Proof, ProofKind, Status};
use crate::err::{Error, Res};
use crate::json::*;
use crate::store::files::{load_obj, with_lock, write_json_durable};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::path::Path;

pub const SCHEMA: u64 = 1;
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Named { pub name: String, pub hash: String }
/// What a run is made of: references (never copies): the workflow and prompts by hash, the policy by hash, the commit.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Refs { pub workflow: Named, pub prompts: Vec<Named>, pub policy_hash: String, pub base_commit: String }
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run { pub schema_version: u64, pub run_id: String, pub run_hash: String, pub refs: Refs, pub created_at: i64 }
/// A unit of change: one branch and worktree, where steps that write go one after the other.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unit { pub id: String, pub branch: String, pub worktree: String }
/// A published artifact or a declared input: its name, its hash and its size.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry { pub name: String, pub sha: String, pub size: u64 }
impl Entry {
    pub fn from_bytes(name: impl Into<String>, bytes: &[u8]) -> Self {
        Self { name: name.into(), sha: super::hash::of_bytes(bytes), size: bytes.len() as u64 }
    }
}
/// What a step is asked to do: every field is part of its identity.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec { pub role: String, pub unit: Unit, pub writes: bool, pub params: Value, pub inputs: Vec<Entry>, pub outputs: Vec<String> }
/// A session that was made after its claim was no longer current: kept as evidence, never as the execution's session.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Late { pub session: String, pub claim: String, pub at: i64 }
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Usage { pub input_tokens: u64, pub output_tokens: u64 }
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub schema_version: u64, pub run_id: String, pub step_id: String, pub iteration: u32, pub attempt: u32,
    pub identity_hash: String, pub spec: Spec, pub rev: u64,
    pub status: Status, pub outcome: Option<Outcome>, pub cancel: Cancel,
    pub claim: Option<String>, pub session: Option<String>, pub late: Vec<Late>, pub proofs: Vec<Proof>,
    pub outputs: Vec<Entry>, pub usage: Option<Usage>, pub created_at: i64, pub updated_at: i64,
}
impl Unit {
    /// Two units of a run clash when one id names two places, or two ids name one branch or one worktree: a worktree is
    /// written by one unit's steps, one after the other.
    pub fn clashes(&self, o: &Unit) -> bool {
        if self.id == o.id { return self != o; }
        self.branch == o.branch || std::path::Path::new(&self.worktree).components().eq(std::path::Path::new(&o.worktree).components())
    }
}
impl Step {
    /// A step not yet launched: `planned`, nothing linked, proved or published. The one place that says what a fresh
    /// attempt is (the first, and each one `next_attempt` makes).
    pub fn fresh(key: &Key, attempt: u32, identity_hash: String, spec: Spec) -> Step {
        let now = crate::clock::now();
        Step { schema_version: SCHEMA, run_id: key.run.clone(), step_id: key.step.clone(), iteration: key.iteration, attempt, identity_hash, spec, rev: 1,
            status: Status::Planned, outcome: None, cancel: Cancel::None, claim: None, session: None, late: vec![], proofs: vec![], outputs: vec![], usage: None, created_at: now, updated_at: now }
    }
    pub fn key(&self) -> Key { Key { run: self.run_id.clone(), step: self.step_id.clone(), iteration: self.iteration } }
    pub fn at(&self) -> Ref { self.key().at(self.attempt) }
    /// The work is known to have stopped (a proof is recorded), so its unit is free and a new attempt may be made.
    pub fn ended(&self) -> bool { !self.proofs.is_empty() }
    /// Nothing of its work is left that could write: a proof of its end, and no cancel still open. Frees its unit's slot and
    /// allows a new attempt. A status alone (`failed`, `timed_out`) is never this.
    pub fn free(&self) -> bool { self.ended() && !matches!(self.cancel, Cancel::Requested | Cancel::Unknown) }
    /// Marks a change: `update` writes it back, as the next `rev`.
    pub fn touch(&mut self) { self.rev += 1; self.updated_at = crate::clock::now(); }
    /// Moves to `to` if the table allows it.
    pub fn go(&mut self, to: Status) -> Res<()> {
        if !self.status.next().contains(&to) { crate::refuse!("{}/{} cannot go from {:?} to {:?}", self.run_id, self.step_id, self.status, to); }
        self.status = to; self.touch(); Ok(())
    }
    /// Records the proof that the work stopped; it must fit the status the execution is in (or about to be in).
    pub fn prove(&mut self, p: Proof, to: Status) -> Res<()> {
        if !p.fits(to) { crate::refuse!("a {:?} proof cannot end an execution that is {:?}", p.kind, to); }
        let from = self.status;
        let from_ok = match p.kind {
            ProofKind::NeverStarted => matches!(from, Status::Planned | Status::Launching),
            ProofKind::Operator => from == Status::Unknown && p.by.is_some(),
            _ => true,
        };
        if !from_ok { crate::refuse!("a {:?} proof does not fit an execution that is {:?} (an operator proof names who, and is for unknown ones)", p.kind, from); }
        self.proofs.push(p); self.touch(); Ok(())
    }
}
/// A record file read as its type: Ok(None) when missing; an error for corrupt, of another schema version, or not fitting.
pub fn read<T: DeserializeOwned>(file: &Path) -> Res<Option<T>> {
    let Some(o) = load_obj(file)? else { return Ok(None) };
    let here = file.display();
    match o.get("schema_version").and_then(Value::as_u64) {
        Some(SCHEMA) => {}
        Some(n) if n > SCHEMA => crate::refuse!("{here} is schema {n}, written by a newer Cooker; this one reads {SCHEMA} and changed nothing"),
        _ => crate::refuse!("{here} has no readable schema_version (this Cooker reads {SCHEMA}); nothing was changed"),
    }
    serde_json::from_value(Value::Object(o)).map(Some).map_err(|e| Error::refused(format!("{here} does not fit schema {SCHEMA}: {e}; nothing was changed")))
}
pub fn write<T: Serialize>(file: &Path, rec: &T) -> Res<()> { write_json_durable(file, &serde_json::to_value(rec)?) }
pub fn run(id: &str) -> Res<Option<Run>> { super::ids::check("run id", id)?; read(&super::ids::run_dir(id).join("run.json")) }
pub fn step(r: &Ref) -> Res<Option<Step>> { read(&r.file()) }
/// The step as it is now; a record that is not there is an error, since the caller holds a reference to it.
pub fn must(r: &Ref) -> Res<Step> { step(r)?.ok_or_else(|| Error::refused(format!("no execution {}/{} #{}-{}", r.key.run, r.key.step, r.key.iteration, r.attempt))) }
/// Changes one step under its run's lock: `f` changes it (calling `touch`, as `go` and `prove` do) and it is written only
/// if it changed. What `f` returns is returned.
pub fn update<T>(r: &Ref, f: impl FnOnce(&mut Step) -> Res<T>) -> Res<(Step, T)> {
    with_lock(&lock(&r.key.run), || {
        let mut s = must(r)?;
        let rev = s.rev;
        let out = f(&mut s)?;
        if s.rev != rev { s.rev = rev + 1; write(&r.file(), &s)?; } // however many times it was touched, one write is one rev
        Ok((s, out))
    })
}
