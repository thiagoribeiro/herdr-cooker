//! `workflow cancel`, `retry` and `settle`. Cancel writes the run's own stop first (so nothing, not even a step with no record yet,
//! starts after it), then asks the engine, then ends and proves each step and check; `cancelled` needs every one proved, else the run
//! needs a person and stays blocked. Retry is the only way a new attempt exists (the contract's `decide::apply`, the policy's limits,
//! a policy not revoked, before anything is changed) and then asks the engine to run the step and what follows again, once per attempt.
use super::effect::{self, Eff, Recon};
use super::engine::Engine;
use super::project::{load, project};
use super::snap::{snap, Start};
use super::yaml::Kind;
use super::{check, rounds};
use crate::err::Res;
use crate::exec::begin::{latest, steps_of};
use crate::exec::ids::Key;
use crate::exec::status::Status;
use crate::json::*;
use crate::step::cancel::{cancel as cancel_step, Cause};

/// Stops the run: the answer is its projection, and what a person must end when something is not proved.
pub fn cancel(eng: &dyn Engine, run: &str) -> Res<Value> {
    let (st, dag) = load(run)?;
    crate::exec::cancel::request_run_cancel(run)?;
    let stopped = eng.stop(&snap(run)?.join("dag.yaml"), run).map_err(|e| e.msg);
    let mut needs = check::reap(run)?;
    for s in steps_of(run)? {
        if s.status.terminal() && matches!(s.cancel, crate::exec::status::Cancel::None | crate::exec::status::Cancel::Confirmed) { continue; }
        needs.extend(cancel_step(&s.at(), Cause::Asked)?.needs);
    }
    let mut v = project(&st, &dag, eng)?;
    v["needs"] = json!(needs);
    if let Err(e) = stopped { v["engine_stop"] = json!(format!("the engine did not take the stop: {e}")); }
    Ok(v)
}
/// Runs `step` and what follows it again in the engine, once for this `tag` (a step, a round, an attempt): asked again, it finds the
/// receipt; a call whose outcome is not known stays unknown for a person (`settle`).
pub fn rerun(eng: &dyn Engine, st: &Start, step: &str, tag: &str) -> Res<Value> {
    let dag = st.verify()?;
    let key = format!("retry-{step}-{tag}");
    effect::once(&st.run, &key, &json!({ "step": step }), || match eng.retry(&dag, &st.run, step) { Ok(()) => Eff::Done(json!(true)), Err(e) => Eff::NotDone(e.msg) },
        |_| Recon::Unknown("it is not known whether the engine took this retry".into()))?.done()
}
/// A new attempt of a failed step or check (policy first), then the engine runs it again.
pub fn retry(eng: &dyn Engine, run: &str, name: &str) -> Res<Value> {
    let (st, dag) = load(run)?;
    if crate::exec::cancel::run_cancelled(run) { crate::refuse!("run {run} was asked to stop: nothing is tried again"); }
    let state = project(&st, &dag, eng)?;
    if matches!(state.s("state"), "unknown" | "requires_intervention" | "running" | "queued") { crate::refuse!("run {run} is {}: nothing is tried again until that is settled", state.s("state")); }
    let Some(step) = dag.step(name) else { crate::refuse!("the workflow has no step `{name}`") };
    let round = rounds::current(run, dag.root())?;
    let tag = match &step.kind {
        Kind::Agent(_) => {
            let Some(s) = latest(&Key::new(run, name, round)?)? else { crate::refuse!("step {name} has no record in round {round}: nothing to try again") };
            match s.status {
                Status::Failed | Status::TimedOut => { let (d, at) = crate::policy::decide::apply(&s, None)?; match at { Some(a) => format!("{round}-{}", a.attempt), None => crate::refuse!("{name} is not tried again: {} {}", d.name(), d.why().unwrap_or("")) } }
                // the same attempt again (its wrapper replays what the record says): the n-th replay of it is its own effect
                Status::NeedsHuman | Status::Completed => format!("{round}-{}-r{}", s.attempt, effect::count(run, &format!("retry-{name}-{round}-{}-r", s.attempt))?),
                st => crate::refuse!("step {name} is {st:?}: a new attempt needs it failed or waiting for a person"),
            }
        }
        Kind::Check => format!("{round}-{}", check::allow_next(&st, name, round).or_else(|_| check::attempt(run, name, round))?),
        _ => format!("{round}-0"),
    };
    rerun(eng, &st, name, &tag)?;
    project(&st, &dag, eng)
}
/// A person says what is true of an effect whose outcome is not known (`workflow settle RUN KEY happened|not-happened`).
pub fn settle(run: &str, key: &str, happened: bool) -> Res<Value> {
    let by = crate::util::env_val("USER").unwrap_or_default();
    effect::settle(run, key, happened, &by)?;
    Ok(json!({ "run": run, "effect": key, "happened": happened }))
}
