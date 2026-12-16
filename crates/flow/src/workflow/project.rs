//! What a run is, read and never stored: the engine's say on the graph and the run (Dagu), the Cooker's records on each step (the
//! contract, the checks), and the run's own marks (cancel, rejection). They are laid side by side and one state comes out, by a table
//! that cannot make a success of a doubt: `succeeded` needs the engine to say so *and* every step of the round approved in the
//! Cooker's own records; an engine that cannot be asked, a status nobody mapped, a run the engine lost, a step failed with no record,
//! an engine that stopped what the Cooker did not ask to stop: `unknown`. A restart of anything is only reading this again.
use super::engine::{Engine, RunView};
use super::snap::Start;
use super::step::dag_of;
use super::yaml::{Dag, Kind};
use super::{check, rounds};
use crate::err::Res;
use crate::exec::begin::{latest, steps_of};
use crate::exec::ids::Key;
use crate::exec::status::{Cancel, Outcome, Status};
use crate::json::*;

/// A step of the Cooker's, in one word.
fn agent_word(run: &str, name: &str, round: u32) -> Res<&'static str> {
    let Some(s) = latest(&Key::new(run, name, round)?)? else { return Ok("not_started") };
    Ok(match (s.status, s.outcome, s.cancel) {
        (_, _, Cancel::Requested | Cancel::Unknown) | (Status::Unknown, ..) => "unknown",
        (Status::Cancelled, ..) => "cancelled",
        (Status::Completed, Some(Outcome::Approved), _) => "approved",
        (Status::Completed, Some(Outcome::ChangesRequired), _) => "changes_required",
        (Status::Completed, ..) => "inconclusive",
        (Status::NeedsHuman, ..) => "needs_you",
        (Status::Failed | Status::TimedOut, ..) => "failed",
        (Status::Planned, ..) => "planned",
        (Status::Launching | Status::Running, ..) => "running",
    })
}
fn check_word(run: &str, name: &str, round: u32) -> Res<&'static str> {
    let n = check::attempt(run, name, round)?;
    Ok(match check::result(run, name, round, n)? {
        Some(v) => match (v.s("status"), v.s("outcome")) { ("completed", "approved") => "approved", ("completed", _) => "changes_required", ("cancelled", _) => "cancelled", _ => "failed" },
        None => if super::effect::state(run, &format!("check-{name}-{round}-{n}"))?.is_some() { "running" } else { "not_started" },
    })
}
/// The state of a run: `queued`, `running`, `waiting_human`, `needs_you`, `changes_required`, `failed`, `succeeded`, `cancelled`,
/// `rejected`, `requires_intervention`, `unknown`.
pub fn run_state(engine: &Result<Option<RunView>, String>, mut steps: Vec<(&str, &str)>, cancelled: bool, rejected: bool, started: bool) -> &'static str {
    steps.retain(|s| s.0 != "human" && s.0 != "verify");
    let any = |w: &str| steps.iter().any(|s| s.1 == w);
    if any("unknown") { return "requires_intervention"; }
    let eng = match engine { Err(_) => return "unknown", Ok(None) => return if cancelled && !steps.iter().any(|s| s.1 == "running") { "cancelled" } else if started { "unknown" } else { "queued" }, Ok(Some(v)) => v.status.as_str() };
    if cancelled {
        return if matches!(eng, "aborted" | "canceled" | "failed" | "succeeded" | "rejected") && !any("running") { if rejected { "rejected" } else { "cancelled" } } else { "requires_intervention" };
    }
    match eng {
        "queued" | "not_started" => "queued",
        "running" => "running",
        "waiting" => "waiting_human",
        "succeeded" => if steps.iter().all(|s| s.1 == "approved") { "succeeded" } else { "unknown" },
        "failed" => if any("needs_you") { "needs_you" } else if any("changes_required") { "changes_required" } else { "failed" }, // also an engine that failed a step the Cooker has approved (its wrapper was cut): a replay, never success
        _ => "unknown", // aborted by something that is not the Cooker's cancel, or a status nobody mapped
    }
}
pub fn project(st: &Start, dag: &Dag, eng: &dyn Engine) -> Res<Value> {
    let run = st.run.as_str();
    let round = rounds::current(run, dag.root())?;
    let engine = eng.status(&super::snap::snap(run)?.join("dag.yaml"), run).map_err(|e| e.msg);
    let mut words = vec![];
    for s in &dag.steps {
        let w = match &s.kind { Kind::Agent(_) => agent_word(run, &s.name, round)?, Kind::Check => check_word(run, &s.name, round)?, _ => "" };
        words.push((s.name.as_str(), w));
    }
    let (rejected, cancelled) = (super::dir(run)?.join("rejected.json").exists(), crate::exec::cancel::run_cancelled(run));
    let state = run_state(&engine, words.clone(), cancelled, rejected, super::start::queued(run));
    let eng_step = |n: &str| engine.as_ref().ok().and_then(|e| e.as_ref()).and_then(|v| v.steps.iter().find(|s| s.name == n)).map(|s| (s.status.clone(), s.error.clone()));
    let steps: Vec<Value> = words.iter().map(|(n, w)| { let e = eng_step(n); json!({ "step": n, "cooker": w, "engine": e.as_ref().map(|e| e.0.clone()), "error": e.map(|e| e.1).filter(|e| !e.is_empty()) }) }).collect();
    let attempts: Vec<Value> = steps_of(run)?.iter().map(|s| json!({ "step": s.step_id, "round": s.iteration, "attempt": s.attempt, "status": s.status, "outcome": s.outcome, "cancel": s.cancel, "session": s.session })).collect();
    Ok(json!({ "schema_version": 1, "run": run, "workflow": st.workflow, "state": state, "round": round, "engine": engine.as_ref().ok().and_then(|e| e.as_ref()).map(|e| e.status.clone()),
        "engine_error": engine.as_ref().err(), "steps": steps, "attempts": attempts }))
}
pub fn load(run: &str) -> Res<(Start, Dag)> { let st = Start::must(run)?; let dag = dag_of(&st)?; Ok((st, dag)) }
