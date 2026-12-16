//! The wrapper a Dagu step runs for an agent step: `workflow step RUN STEP --role ROLE`. It follows the Cooker's own step of the
//! round the run is in (`agent run`'s code) and reads no state of the engine: a re-run of it (an engine's retry, a person's, a wrapper
//! lost with the agent alive) finds the same step, the same session or the same result, and **makes no attempt and no round**: a new
//! attempt is `workflow retry`, a new round is `workflow decide`. It starts a step only when what it depends on is approved in the
//! round, so a late or repeated call cannot start work out of order. The snapshot is read back checked before anything is used.
use super::{check, inputs, rounds, snap::Start, yaml::{Dag, Kind}};
use crate::err::Res;
use crate::exec::begin::latest;
use crate::exec::ids::Key;
use crate::exec::record::{Spec, Step};
use crate::exec::status::{Outcome, Status};
use crate::json::*;
use crate::step::cancel::Settled;
use crate::step::drive::{wait, Ask, Job};
use crate::step::request::{begin, Request};

/// The workflow as the run was started with it.
pub fn dag_of(st: &Start) -> Res<Dag> { serde_json::from_slice(&st.read("dag.json")?).map_err(|e| crate::err::Error::refused(format!("run {}: dag.json is not a workflow: {e}", st.run))) }
/// What a step needs before it starts: each step it depends on is approved in this round.
pub fn ready(st: &Start, dag: &Dag, name: &str, round: u32) -> Res<()> {
    let s = dag.step(name).ok_or_else(|| crate::err::Error::refused(format!("the workflow has no step `{name}`")))?;
    for d in &s.depends {
        let ok = match dag.step(d).map(|x| &x.kind) {
            Some(Kind::Agent(_)) => latest(&Key::new(&st.run, d, round)?)?.is_some_and(|x| x.status == Status::Completed && x.outcome == Some(Outcome::Approved)),
            Some(Kind::Check) => check::approved(&st.run, d, round),
            _ => false,
        };
        if !ok { crate::refuse!("step `{name}` waits for `{d}`, which is not approved in round {round}: nothing is started out of order"); }
    }
    Ok(())
}
/// The round this call belongs to. The engine's own count of a human's push-backs, when it sets one, must be the round's: a value
/// that is not is a call that is not for this round (a replay, a jump), and nothing is started.
pub fn round(st: &Start, dag: &Dag) -> Res<u32> {
    let r = rounds::current(&st.run, dag.root())?;
    if let Some(n) = std::env::var("DAG_PUSHBACK_ITERATION").ok().and_then(|v| v.parse::<u64>().ok()).filter(|n| *n > 0) {
        let have = rounds::root_of(&st.run, dag.root(), r)?.map(|s| rounds::pushbacks(&s)).unwrap_or(0);
        if n != have { crate::refuse!("the engine is at push-back {n} and round {r} of run {} is at {have}: this call is not for this round", st.run); }
    }
    Ok(r)
}
/// The request this step makes in this round: the one it already made, or what its role and its inputs say.
fn request(st: &Start, dag: &Dag, name: &str, role: &str, round: u32) -> Res<Request> {
    let key = Key::new(&st.run, name, round)?;
    let p = crate::exec::policy::get(&st.policy_hash)?;
    let r = p.policy.role(role)?;
    let (spec, ins) = match latest(&key)? {
        Some(s) => { let ins = inputs::for_role(st, r, round)?; (s.spec, ins) }
        None => {
            ready(st, dag, name, round)?;
            let ins = inputs::for_role(st, r, round)?;
            (Spec { role: role.into(), unit: st.unit.clone(), writes: r.writes, params: json!({}), inputs: ins.iter().map(|i| i.entry.clone()).collect(), outputs: r.outputs.clone() }, ins)
        }
    };
    Ok(Request { run_id: st.run.clone(), step_id: name.into(), iteration: round, refs: super::start::refs_of(st), spec, prompt: inputs::prompt(&st.read(&format!("prompts/{role}.md"))?, &ins) })
}
/// Follows the step; `None`: the run was asked to stop and nothing was done.
pub fn run(run: &str, name: &str, role: &str, ask: &dyn Fn() -> Ask) -> Res<Option<Settled>> {
    let st = Start::must(run)?;
    st.verify()?;
    if crate::exec::cancel::run_cancelled(run) { return Ok(None); }
    let dag = dag_of(&st)?;
    if !dag.step(name).is_some_and(|s| s.kind == Kind::Agent(role.into())) { crate::refuse!("the workflow has no agent step `{name}` of role `{role}`"); }
    let (q, round) = { let r = round(&st, &dag)?; (request(&st, &dag, name, role, r)?, r) };
    let _ = round;
    let (at, prompt) = (begin(&q)?, q.prompt);
    let timeout_ms = crate::policy::launch::timeout(&at, None)?.map(|ms| ms as i64);
    Ok(Some(wait(&Job { repo: std::path::Path::new(&st.repo), at, prompt, timeout_ms }, ask)?))
}
/// The step's record in the run's current round, if there is one.
pub fn current(run: &str, name: &str) -> Res<Option<Step>> { let st = Start::must(run)?; let dag = dag_of(&st)?; latest(&Key::new(run, name, rounds::current(run, dag.root())?)?) }
