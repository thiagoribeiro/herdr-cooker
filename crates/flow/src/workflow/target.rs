//! What a confirmation is bound to: the run, the step, the round, the attempt and what was shown of the evidence, made when the person
//! was asked and checked again by the function that applies the effect (right before its one-time effect, which is keyed by that round
//! and attempt), so a selection that moved, evidence that changed or a round that went on cannot send a "yes" to another object.
use super::decide::evidence;
use super::snap::Start;
use super::yaml::{Dag, Kind};
use super::{check, rounds};
use crate::err::Res;
use crate::exec::begin::latest;
use crate::exec::hash::of_value;
use crate::exec::ids::Key;
use crate::json::*;

#[derive(Clone, Debug, PartialEq, Eq)]
/// `step` "" is the round's first step (a decision on the round).
pub struct Target { pub run: String, pub step: String, pub round: u32, pub attempt: u32, pub seen: String }
/// The attempt of a step in a round: the contract's latest for an agent step, the latest a person allowed for a check, 0 for the engine's own.
pub fn attempt_of(run: &str, dag: &Dag, step: &str, round: u32) -> Res<u32> {
    let step = if step.is_empty() { dag.root() } else { step };
    let Some(s) = dag.step(step) else { crate::refuse!("the workflow has no step `{step}`") };
    Ok(match s.kind {
        Kind::Agent(_) => latest(&Key::new(run, step, round)?)?.map_or(0, |s| s.attempt),
        Kind::Check => check::attempt(run, step, round)?,
        _ => 0,
    })
}
/// What a round shows of itself that a decision rests on: each step's attempt and state (not when it was touched) and the evidence
/// (or why it is not open). A hash of it, so that any change of what was shown is a different object.
pub fn seen(st: &Start, dag: &Dag, round: u32) -> Res<String> {
    let mut steps = vec![];
    for s in &dag.steps {
        steps.push(match &s.kind {
            Kind::Agent(_) => json!(latest(&Key::new(&st.run, &s.name, round)?)?.map(|x| json!([x.attempt, x.status, x.outcome, x.cancel]))),
            Kind::Check => json!([check::attempt(&st.run, &s.name, round)?, check::word(&st.run, &s.name, round)?]),
            _ => Value::Null,
        });
    }
    let ev = match evidence(st, dag, round) { Ok(v) => v, Err(why) => json!({ "open": why }) };
    Ok(of_value(&json!({ "round": round, "steps": steps, "evidence": ev })))
}
/// The object of a decision on `step` as it is now.
pub fn of(st: &Start, dag: &Dag, step: &str) -> Res<Target> {
    let round = rounds::deciding(&st.run, dag.root())?;
    Ok(Target { run: st.run.clone(), step: step.into(), round, attempt: attempt_of(&st.run, dag, step, round)?, seen: seen(st, dag, round)? })
}
impl Target {
    /// Refuses, with what moved, unless the object is the one this was made for.
    pub fn check(&self, st: &Start, dag: &Dag) -> Res<()> {
        if self.run != st.run { crate::refuse!("this was asked about run {}, not {}: nothing was done", self.run, st.run); }
        let now = of(st, dag, &self.step)?;
        let what = if now.round != self.round { format!("the run is in round {} now, not {}", now.round, self.round) }
            else if now.attempt != self.attempt { format!("{} is at attempt {} now, not {}", self.step, now.attempt, self.attempt) }
            else if now.seen != self.seen { "what was shown of its steps or its evidence is not what is there now".to_string() }
            else { return Ok(()) };
        crate::refuse!("it changed after you were asked ({what}): nothing was done; look at it again")
    }
}
