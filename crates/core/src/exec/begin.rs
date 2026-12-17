//! Making a run and its steps, once: asking again for the same identity with the same inputs gives back what exists, with
//! other inputs it is refused. A new attempt is made only by `next_attempt`, only after the last one is known to be over.
use super::hash::{hex_of, of_value};
use super::ids::{check, run_dir, Key, Ref};
use super::record::{self, Refs, Run, Spec, Step, SCHEMA};
use super::status::Status;
use crate::err::Res;
use crate::json::*;
use crate::store::files::with_lock;

fn named_ok(list: &[super::record::Named], what: &str) -> Res<()> {
    for n in list { check(what, &n.name)?; hex_of(&n.hash)?; }
    Ok(())
}
/// A run, made once. The same run id with the same references gives back the run; other references are refused.
pub fn create_run(run_id: &str, mut refs: Refs) -> Res<Run> {
    check("run id", run_id)?;
    refs.prompts.sort_by(|a, b| a.name.cmp(&b.name));
    named_ok(std::slice::from_ref(&refs.workflow), "workflow name")?; named_ok(&refs.prompts, "prompt name")?; hex_of(&refs.policy_hash)?;
    if refs.base_commit.trim().is_empty() { crate::refuse!("a run needs its base commit"); }
    let run_hash = of_value(&json!({ "run_id": run_id, "refs": serde_json::to_value(&refs)? }));
    with_lock(&super::ids::lock(run_id), || {
        if let Some(old) = record::run(run_id)? {
            if old.run_hash != run_hash { crate::refuse!("run {run_id} already exists with other references (workflow, prompts, policy or commit)"); }
            return Ok(old);
        }
        let run = Run { schema_version: SCHEMA, run_id: run_id.into(), run_hash, refs, created_at: crate::clock::now() };
        record::write(&run_dir(run_id).join("run.json"), &run)?;
        Ok(run)
    })
}
/// Every attempt of every step of a run, as they are on disk. A record that cannot be read is an error.
pub fn steps_of(run: &str) -> Res<Vec<Step>> {
    let mut out = vec![];
    for step in subdirs(&run_dir(run)) { for at in subdirs(&step) { if let Some(s) = record::read::<Step>(&at.join("step.json"))? { out.push(s); } } }
    Ok(out)
}
fn subdirs(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut v: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.path().is_dir()).map(|e| e.path()).collect();
    v.sort(); v
}
/// The latest attempt of a step in an iteration: the highest one that has its record. A folder left empty by a write that
/// failed (a `next_attempt` cut short) is not an attempt, and never hides the one before it.
pub fn latest(key: &Key) -> Res<Option<Step>> {
    let dir = run_dir(&key.run).join(&key.step);
    let prefix = format!("{}-", key.iteration);
    let last = subdirs(&dir).iter().filter(|d| d.join("step.json").exists())
        .filter_map(|d| d.file_name()?.to_str()?.strip_prefix(&prefix)?.parse::<u32>().ok()).max();
    match last { Some(n) => record::step(&key.at(n)), None => Ok(None) }
}
fn identity(run_hash: &str, key: &Key, spec: &Spec) -> Res<String> {
    Ok(of_value(&json!({ "run": run_hash, "step": key.step, "iteration": key.iteration, "spec": serde_json::to_value(spec)? })))
}
fn unique<'a>(what: &str, names: impl Iterator<Item = &'a String>) -> Res<()> {
    let mut seen = std::collections::HashSet::new();
    for n in names { check(what, n)?; if !seen.insert(n) { crate::refuse!("{what} `{n}` is there twice"); } }
    Ok(())
}
/// A step, made once (as attempt 1, `planned`). Asked again with the same key and the same spec, it is the step as it is
/// now, in any state: nothing is made, nothing is launched. With another spec (inputs, params, unit, outputs, role, or
/// the run's references) it is refused.
pub fn begin_step(key: &Key, mut spec: Spec) -> Res<Step> {
    check("role", &spec.role)?; check("unit id", &spec.unit.id)?;
    spec.inputs.sort_by(|a, b| a.name.cmp(&b.name)); spec.outputs.sort();
    unique("input", spec.inputs.iter().map(|e| &e.name))?; unique("output", spec.outputs.iter())?;
    for e in &spec.inputs { hex_of(&e.sha)?; }
    with_lock(&super::ids::lock(&key.run), || {
        let Some(run) = record::run(&key.run)? else { crate::refuse!("no run {}: make it first", key.run) };
        let identity_hash = identity(&run.run_hash, key, &spec)?;
        if let Some(old) = latest(key)? {
            if old.identity_hash != identity_hash { crate::refuse!("{}/{} (iteration {}) already exists with other inputs: ask with the same ones, or a new step id or iteration", key.run, key.step, key.iteration); }
            return Ok(old);
        }
        if super::cancel::run_cancelled(&key.run) { crate::refuse!("run {} was asked to stop: {} is not made", key.run, key.step); }
        if let Some(o) = steps_of(&key.run)?.iter().find(|o| o.spec.unit.clashes(&spec.unit)) {
            crate::refuse!("unit {} clashes with unit {} ({}/{}: branch {}, worktree {}): one worktree, one unit", spec.unit.id, o.spec.unit.id, o.run_id, o.step_id, o.spec.unit.branch, o.spec.unit.worktree);
        }
        let s = Step::fresh(key, 1, identity_hash, spec);
        record::write(&s.at().file(), &s)?;
        Ok(s)
    })
}
/// The next attempt of a step, made by the Cooker and never by an engine's restart. Only the latest attempt, only when it
/// is `failed` or `timed_out`, only once its work is known to be over (a proof) and no cancel is still open. Asked again
/// for the same attempt it gives back the one made.
pub fn next_attempt(r: &Ref) -> Res<Step> {
    with_lock(&r.lock(), || {
        let last = record::must(r)?;
        if let Some(next) = record::step(&r.key.at(r.attempt + 1))? { return Ok(next); }
        if super::cancel::run_cancelled(&r.key.run) { crate::refuse!("run {} was asked to stop: no new attempt of {}", r.key.run, r.key.step); }
        if let Some(l) = latest(&r.key)? { if l.attempt != r.attempt { crate::refuse!("attempt {} is not the latest ({})", r.attempt, l.attempt); } }
        if !matches!(last.status, Status::Failed | Status::TimedOut) { crate::refuse!("attempt {} is {:?}: only a failed or timed out attempt is tried again", last.attempt, last.status); }
        if !last.free() { crate::refuse!("attempt {} has no proof that its work stopped (or a cancel is still open): a new one could run beside it", last.attempt); }
        let s = Step::fresh(&r.key, last.attempt + 1, last.identity_hash, last.spec);
        record::write(&s.at().file(), &s)?;
        Ok(s)
    })
}
