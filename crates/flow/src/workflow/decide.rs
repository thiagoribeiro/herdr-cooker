//! What a person (and only a person) decides at the end of a round, and the wrapper that checks it held: `approve`, `push-back`,
//! `fix`, `reject`. Approving writes down, by hash, what was approved (each step's gate and approval, each check's report, the
//! definition) and only then answers the engine's human step; the workflow's last step (`workflow verify`) reads all of it again,
//! so a unit, an output or a report changed after the approval stops the run. A push-back or a fix is a new round of the first step:
//! the contract's own iteration, inside the policy's `max_rounds`, made before the engine is asked and found again by the same call.
use super::control::{cancel, rerun};
use super::effect::{once, Eff, Recon};
use super::engine::Engine;
use super::project::{load, project};
use super::snap::{snap, Start};
use super::target::Target;
use super::yaml::{Dag, Kind};
use super::{check, rounds};
use crate::err::Res;
use crate::exec::begin::latest;
use crate::exec::hash::of_value;
use crate::exec::ids::Key;
use crate::exec::status::{Outcome, Status};
use crate::json::*;

fn human(dag: &Dag) -> &str { dag.steps.iter().find(|s| matches!(s.kind, Kind::Human { .. })).map(|s| s.name.as_str()).unwrap_or("") }
/// What a round approved, read now: every agent step's gate (its barrier, its record, its inputs, the unit) and approval, every
/// check's report. An `Err` says what is not open.
pub fn evidence(st: &Start, dag: &Dag, round: u32) -> Result<Value, String> {
    let (mut steps, mut checks) = (vec![], vec![]);
    for s in &dag.steps {
        match &s.kind {
            Kind::Agent(_) => {
                let step = latest(&Key::new(&st.run, &s.name, round).map_err(|e| e.msg)?).map_err(|e| e.msg)?.ok_or_else(|| format!("step {} has no record in round {round}", s.name))?;
                let a = crate::policy::gate::check(&step).map_err(|w| format!("step {}: {w}", s.name))?;
                steps.push(json!({ "step": s.name, "attempt": step.attempt, "identity": step.identity_hash, "approval": of_value(&serde_json::to_value(&a).unwrap_or_default()) }));
            }
            Kind::Check => {
                if !check::approved(&st.run, &s.name, round) { return Err(format!("check {} is not approved in round {round}", s.name)); }
                let r = check::report(&st.run, &s.name, round).map_err(|e| e.msg)?.ok_or_else(|| format!("check {} has no report", s.name))?;
                checks.push(json!({ "check": s.name, "report": r.entry.sha }));
            }
            _ => {}
        }
    }
    Ok(json!({ "round": round, "definition": st.definition, "dag": st.files.get("dag.yaml"), "steps": steps, "checks": checks }))
}
fn approval_file(run: &str, round: u32) -> Res<std::path::PathBuf> { Ok(super::dir(run)?.join(format!("approval-{round}.json"))) }
/// The workflow's last step: the approval is there and everything it was made of still is what it was.
pub fn verify(run: &str) -> Res<Result<(), String>> {
    let (st, dag) = load(run)?;
    st.verify()?;
    if crate::exec::cancel::run_cancelled(run) { return Ok(Err("the run was asked to stop".into())); }
    verify_round(&st, &dag, rounds::current(run, dag.root())?)
}
pub(super) fn verify_round(st: &Start, dag: &Dag, round: u32) -> Res<Result<(), String>> {
    let run = &st.run;
    let Ok(b) = std::fs::read(approval_file(run, round)?) else { return Ok(Err(format!("round {round} was not approved"))) };
    let kept: Value = serde_json::from_slice(&b).map_err(|e| crate::err::Error::refused(format!("the approval is not readable: {e}")))?;
    if kept.i("schema_version") != 1 || kept.s("run") != run { return Ok(Err("the approval is for another run or schema".into())); }
    Ok(evidence(st, dag, round).and_then(|now| if &now == kept.at("evidence") { Ok(()) } else { Err("what was approved is not what is there now".into()) }))
}
/// What a person may decide about a run in this state: the one table the guards below and the boards' buttons both read.
pub fn open(state: &str) -> &'static [&'static str] {
    match state { "waiting_human" => &["approve", "push-back", "reject"], "changes_required" => &["fix"], _ => &[] }
}
fn waiting(eng: &dyn Engine, st: &Start, dag: &Dag) -> Res<Value> {
    let v = project(st, dag, eng)?;
    if !open(v.s("state")).contains(&"approve") { crate::refuse!("run {} is {}: a decision is for a run waiting for a person", st.run, v.s("state")); }
    Ok(v)
}
/// Approves the round: the record, then the engine's human step.
pub fn approve(eng: &dyn Engine, run: &str, pin: Option<&Target>) -> Res<Value> {
    let (st, dag) = load(run)?;
    let dagfile = st.verify()?;
    waiting(eng, &st, &dag)?;
    let round = rounds::current(run, &dag.root().to_string())?;
    let ev = evidence(&st, &dag, round).map_err(crate::err::Error::refused)?;
    if let Some(p) = pin { p.check(&st, &dag)?; } // the object asked about is the one approved, checked where the approval is written
    let f = approval_file(run, round)?;
    crate::store::files::write_first(&f, serde_json::to_string_pretty(&json!({ "schema_version": 1, "run": run, "evidence": ev, "at": crate::clock::now() }))?.as_bytes(), Some(0o444))?;
    let kept: Value = serde_json::from_slice(&std::fs::read(&f)?)?;
    if kept.at("evidence") != &ev { crate::refuse!("round {round} was approved on other evidence, which is not what is there now"); }
    once(run, &format!("approve-{round}"), &json!({}), || match eng.complete(&dagfile, run, human(&dag)) { Ok(()) => Eff::Done(json!(true)), Err(e) => Eff::NotDone(e.msg) }, |_| Recon::NotHappened)?.done()?;
    project(&st, &dag, eng)
}
/// A person's words send the round back: a new round of the first step with them as its input, then the engine rewinds.
pub fn push_back(eng: &dyn Engine, run: &str, feedback: &std::path::Path, pin: Option<&Target>) -> Res<Value> {
    let (st, dag) = load(run)?;
    let dagfile = st.verify()?;
    waiting(eng, &st, &dag)?;
    if let Some(p) = pin { p.check(&st, &dag)?; }
    let bytes = std::fs::read(feedback).map_err(|e| crate::err::Error::refused(format!("{}: {e}", feedback.display())))?;
    if bytes.is_empty() || bytes.len() > 65536 { crate::refuse!("the feedback is 1 byte to 64 KiB"); }
    let (round, root) = (rounds::deciding(run, dag.root())?, dag.root());
    let Some(first) = rounds::root_of(run, root, round)? else { crate::refuse!("round {round} has no first step") };
    let pb = rounds::pushbacks(&first);
    let (entry, _) = rounds::keep_feedback(run, round + 1, &bytes)?;
    crate::policy::decide::next_round(&first, root, &[entry.clone()], Some(pb + 1))?;
    // the engine's own guard (`--expected-iteration`) is what makes asking again safe: the same push-back is refused as already made
    once(run, &format!("pushback-{}", round + 1), &json!({}), || match eng.push_back(&dagfile, run, human(&dag), pb as u32) {
        Ok(()) => Eff::Done(json!(true)), Err(e) if e.msg.contains("push-back iteration") => Eff::Done(json!("already")), Err(e) => Eff::NotDone(e.msg) }, |_| Recon::NotHappened)?.done()?;
    project(&st, &dag, eng)
}
/// A round that asked for changes (a reviewer's `changes_required`, a check that failed) starts the next one, with what it said as input.
pub fn fix(eng: &dyn Engine, run: &str, pin: Option<&Target>) -> Res<Value> {
    let (st, dag) = load(run)?;
    st.verify()?;
    if let Some(p) = pin { p.check(&st, &dag)?; } // what was asked about first: a round that moved on says so
    let v = project(&st, &dag, eng)?;
    if crate::exec::cancel::run_cancelled(run) || v.s("engine") != "failed" { crate::refuse!("run {run} is {}: a fix is for a run that failed asking for changes", v.s("state")); }
    let (round, root) = (rounds::deciding(run, dag.root())?, dag.root());
    let asked = dag.steps.iter().rev().find_map(|s| latest(&Key::new(run, &s.name, round).ok()?).ok().flatten().filter(|x| x.status == Status::Completed && x.outcome == Some(Outcome::ChangesRequired)));
    match asked {
        Some(s) => { match crate::policy::decide::decide(&s) { crate::policy::decide::Decision::Fix => {} d => crate::refuse!("{} is not fixed: {} {}", s.step_id, d.name(), d.why().unwrap_or("")) } crate::policy::decide::next_round(&s, root, &s.outputs, None)?; }
        None => {
            let mut failed_check = None;
            for c in dag.steps.iter().filter(|s| s.kind == Kind::Check) {
                if check::asked_for_changes(run, &c.name, round)? {
                    failed_check = Some(c);
                    break;
                }
            }
            let Some(c) = failed_check else { crate::refuse!("nothing asked for changes in round {round}") };
            let r = check::report(run, &c.name, round)?.ok_or_else(|| crate::err::Error::refused("the failed check has no report"))?;
            let Some(first) = rounds::root_of(run, root, round)? else { crate::refuse!("round {round} has no first step") };
            crate::policy::decide::next_round(&first, root, &[r.entry], None)?;
        }
    }
    rerun(eng, &st, root, &format!("{}-1", round + 1))?;
    project(&st, &dag, eng)
}
/// The person says no: the run's stop, and the reason kept.
pub fn reject(eng: &dyn Engine, run: &str, pin: Option<&Target>) -> Res<Value> {
    let (st, dag) = load(run)?;
    waiting(eng, &st, &dag)?;
    if let Some(p) = pin { p.check(&st, &dag)?; }
    crate::store::files::write_first(&super::dir(run)?.join("rejected.json"), serde_json::json!({ "at": crate::clock::now() }).to_string().as_bytes(), Some(0o444))?;
    let _ = snap(run)?;
    cancel(run, Some(eng))
}
