//! `workflow cancel`, `retry` and `settle`. Cancel writes the run's own stop first (so nothing, not even a step with no record yet,
//! starts after it), then asks the engine, then ends and proves each step and check; `cancelled` needs every one proved, else the run
//! needs a person and stays blocked. Retry is the only way a new attempt exists (the contract's `decide::apply`, the policy's limits,
//! a policy not revoked, before anything is changed) and then asks the engine to run the step and what follows again, once per attempt.
use super::effect::{self, Eff, Recon};
use super::engine::{Engine, RetryError};
use super::project::{load, project};
use super::snap::Start;
use super::target::Target;
use super::yaml::Kind;
use super::{check, rounds};
use crate::err::Res;
use crate::exec::begin::{latest, steps_of};
use crate::exec::ids::Key;
use crate::exec::status::Status;
use crate::json::*;
use crate::step::cancel::{cancel as cancel_step, Cause};

/// Stops the run: the answer is its projection, and what a person must end when something is not proved.
pub fn cancel(run: &str, eng: Option<&dyn Engine>) -> Res<Value> {
    let st = Start::must(run)?;
    crate::exec::cancel::request_run_cancel(run)?;
    let initialized = eng.is_none().then(super::dagu::engine_or_missing);
    let eng = eng.or(initialized.as_deref()).expect("an engine or its refusal");
    let stopped = st.verify().and_then(|file| eng.stop(&file, run)).map_err(|e| e.msg);
    let mut needs = check::reap(run)?;
    for s in steps_of(run)? {
        if s.status.terminal() && matches!(s.cancel, crate::exec::status::Cancel::None | crate::exec::status::Cancel::Confirmed) { continue; }
        needs.extend(cancel_step(&s.at(), Cause::Asked)?.needs);
    }
    let dag = super::step::dag_of(&st)?;
    let mut v = project(&st, &dag, eng)?;
    v["needs"] = json!(needs);
    if let Err(e) = stopped { v["engine_stop"] = json!(format!("the engine did not take the stop: {e}")); }
    Ok(v)
}
/// Runs `step` and what follows it again in the engine, once for this `tag` (a step, a round, an attempt): asked again, it finds the
/// receipt; a call whose outcome is not known stays unknown for a person (`settle`).
pub fn rerun(eng: &dyn Engine, st: &Start, step: &str, tag: &str) -> Res<Value> {
    retry_effect(eng, st, step, tag, "")
}
fn retry_effect(eng: &dyn Engine, st: &Start, step: &str, tag: &str, from: &str) -> Res<Value> {
    let dag = st.verify()?;
    let key = format!("retry-{step}-{tag}");
    effect::once(&st.run, &key, &json!({ "step": step, "from": from }), || match eng.retry(&dag, &st.run, step) {
        Ok(()) => Eff::Done(json!(true)),
        Err(RetryError::Refused(why)) => Eff::NotDone(why),
        Err(RetryError::Unknown(why)) => Eff::Unsure(why),
    },
        |_| Recon::Unknown("it is not known whether the engine took this retry".into()))?.done()
}
/// The states of a run in which a step may be tried again (the guard of `retry` and the boards' button both read this): at rest, and not in doubt.
pub fn retry_open(state: &str) -> bool { matches!(state, "failed" | "changes_required" | "needs_you" | "waiting_human") }
/// A new attempt of a failed step or check (policy first), then the engine runs it again.
pub fn retry(eng: &dyn Engine, run: &str, name: &str, pin: Option<&Target>) -> Res<Value> {
    let (st, dag) = load(run)?;
    if crate::exec::cancel::run_cancelled(run) { crate::refuse!("run {run} was asked to stop: nothing is tried again"); }
    let view = super::project::observe(&st, eng);
    let state = super::project::observed(&st, &dag, &view)?;
    if !retry_open(state.s("state")) { crate::refuse!("run {run} is {}: nothing is tried again until that is settled", state.s("state")); }
    let Some(step) = dag.step(name) else { crate::refuse!("the workflow has no step `{name}`") };
    let round = rounds::current(run, dag.root())?;
    crate::exec::policy::get(&st.policy_hash)?.launchable()?;
    if let Some(p) = pin { if p.step != name { crate::refuse!("this was asked about step {}, not {name}: nothing was done", p.step); } p.check(&st, &dag)?; } // before any attempt is made
    let mut from = "";
    let tag = match &step.kind {
        Kind::Agent(_) => {
            let Some(s) = latest(&Key::new(run, name, round)?)? else { crate::refuse!("step {name} has no record in round {round}: nothing to try again") };
            match s.status {
                Status::Failed | Status::TimedOut => { let (d, at) = crate::policy::decide::apply(&s, None)?; match at { Some(a) => format!("{round}-{}", a.attempt), None => crate::refuse!("{name} is not tried again: {} {}", d.name(), d.why().unwrap_or("")) } }
                Status::Planned if s.attempt > 1 => format!("{round}-{}", s.attempt),
                Status::NeedsHuman | Status::Completed => {
                    from = view.as_ref().ok().and_then(Option::as_ref)
                        .and_then(|v| v.steps.iter().find(|step| step.name == name)).map_or("", |step| step.stdout.as_str());
                    let prefix = format!("retry-{name}-{round}-{}-r", s.attempt);
                    format!("{round}-{}-r{}", s.attempt, effect::replay_index(run, &prefix, from)?)
                }
                st => crate::refuse!("step {name} is {st:?}: a new attempt needs it failed or waiting for a person"),
            }
        }
        Kind::Check => format!("{round}-{}", check::allow_next(&st, name, round)?),
        _ => format!("{round}-0"),
    };
    retry_effect(eng, &st, name, &tag, from)?;
    project(&st, &dag, eng)
}
/// A person says what is true of an effect whose outcome is not known (`workflow settle RUN KEY happened|not-happened`).
pub fn settle(run: &str, key: &str, happened: bool) -> Res<Value> {
    let by = crate::util::env_val("USER").unwrap_or_default();
    effect::settle(run, key, happened, &by)?;
    Ok(json!({ "run": run, "effect": key, "happened": happened }))
}
