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
/// The state of a run: `queued`, `running`, `waiting_human`, `needs_you`, `changes_required`, `failed`, `succeeded`, `cancelled`,
/// `rejected`, `requires_intervention`, `unknown`.
fn run_state(engine: &Result<Option<RunView>, String>, words: impl Iterator<Item = &'static str> + Clone, cancelled: bool, rejected: bool, started: bool) -> &'static str {
    let any = |w: &str| words.clone().any(|word| word == w);
    if any("unknown") { return "requires_intervention"; }
    let eng = match engine { Err(_) => return "unknown", Ok(None) => return if cancelled && !any("running") { "cancelled" } else if started { "unknown" } else { "queued" }, Ok(Some(v)) => v.status.as_str() };
    if cancelled {
        return if matches!(eng, "aborted" | "canceled" | "failed" | "succeeded" | "rejected") && !any("running") { if rejected { "rejected" } else { "cancelled" } } else { "requires_intervention" };
    }
    match eng {
        "queued" | "not_started" => "queued",
        "running" => "running",
        "waiting" => "waiting_human",
        "succeeded" => if words.clone().all(|word| word == "approved") { "succeeded" } else { "unknown" },
        "failed" => if any("needs_you") { "needs_you" } else if any("changes_required") { "changes_required" } else { "failed" }, // also an engine that failed a step the Cooker has approved (its wrapper was cut): a replay, never success
        _ => "unknown", // aborted by something that is not the Cooker's cancel, or a status nobody mapped
    }
}
pub fn project(st: &Start, dag: &Dag, eng: &dyn Engine) -> Res<Value> { observed(st, dag, &observe(st, eng)) }
pub(super) fn observe(st: &Start, eng: &dyn Engine) -> Result<Option<RunView>, String> {
    let snap = super::snap::snap(&st.run).map_err(|e| e.msg)?;
    eng.status(&snap.join("dag.yaml"), &st.run).map_err(|e| e.msg)
}
pub(super) fn observed(st: &Start, dag: &Dag, engine: &Result<Option<RunView>, String>) -> Res<Value> {
    let run = st.run.as_str();
    let round = rounds::current(run, dag.root())?;
    let mut words = vec![];
    for s in &dag.steps {
        let w = match &s.kind {
            Kind::Agent(_) => Some(agent_word(run, &s.name, round)?),
            Kind::Check => Some(check::word(run, &s.name, round)?),
            Kind::Human { .. } | Kind::Verify => None,
        };
        words.push((s.name.as_str(), w));
    }
    let (rejected, cancelled) = (super::dir(run)?.join("rejected.json").exists(), crate::exec::cancel::run_cancelled(run));
    let mut state = run_state(engine, words.iter().filter_map(|(_, word)| *word), cancelled, rejected, super::start::queued(run));
    let approval_error = if state == "succeeded" {
        match st.verify().and_then(|_| super::decide::verify_round(st, dag, round)) {
            Ok(Ok(())) => None,
            Ok(Err(why)) => Some(why),
            Err(e) => Some(e.msg),
        }
    } else { None };
    if approval_error.is_some() { state = "unknown"; }
    let view = engine.as_ref().ok().and_then(Option::as_ref);
    let status_of = |name: &str| view.and_then(|v| v.steps.iter().find(|s| s.name == name)).map_or("", |s| s.status.as_str());
    let word_of = |name: &str| words.iter().find(|(n, _)| *n == name).and_then(|(_, w)| *w).unwrap_or("");
    let steps: Vec<Value> = dag.steps.iter().map(|s| {
        let (w, eng) = (word_of(&s.name), status_of(&s.name));
        let started = !matches!(w, "" | "not_started" | "planned") || !matches!(eng, "" | "not_started" | "queued");
        // why a step that has not begun is not running: the first step before it that is not done, or the person it waits for
        let blocked = if eng == "waiting" { Some("waiting for you".to_string()) } else if started { None } else {
            s.depends.iter().find(|d| word_of(d) != "approved" && status_of(d) != "succeeded").map(|d| format!("waits for {d} ({})", [word_of(d), status_of(d)].into_iter().find(|x| !x.is_empty()).unwrap_or("not begun")))
        };
        let step = view.and_then(|v| v.steps.iter().find(|x| x.name == s.name));
        json!({ "step": s.name, "cooker": w, "engine": step.map(|x| &x.status), "error": step.map(|x| &x.error).filter(|e| !e.is_empty()), "depends": s.depends, "blocked": blocked })
    }).collect();
    let attempts: Vec<Value> = steps_of(run)?.iter().map(|s| json!({ "step": s.step_id, "round": s.iteration, "attempt": s.attempt, "status": s.status, "outcome": s.outcome, "cancel": s.cancel, "session": s.session,
        "role": s.spec.role, "usage": s.usage, "outputs": s.outputs.iter().map(|e| json!({ "name": e.name, "sha": e.sha })).collect::<Vec<_>>(), "late": s.late.len(), "created_at": s.created_at, "updated_at": s.updated_at })).collect();
    Ok(json!({ "schema_version": 1, "run": run, "workflow": st.workflow, "state": state, "round": round, "engine": view.map(|e| &e.status),
        "engine_error": engine.as_ref().err(), "approval_error": approval_error, "steps": steps, "attempts": attempts }))
}
pub fn load(run: &str) -> Res<(Start, Dag)> { let st = Start::must(run)?; let dag = dag_of(&st)?; Ok((st, dag)) }
