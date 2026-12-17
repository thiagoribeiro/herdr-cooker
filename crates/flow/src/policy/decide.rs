//! What may follow an attempt, one table, read from its record, its policy and its gate. A technical failure may be tried again
//! (`Retry`), or on the policy's next agent (`Fallback`, only when the program refused its model), inside `max_retries` and with a
//! proof that the work stopped; a push-back (`changes_required`) may start another round of a step (`Fix`) inside `max_rounds`;
//! everything else waits for a person (`Human`) or stops (`Stop`). Nothing is decided on `needs_human`, `unknown`, an invalid
//! result or a closed gate. Only `apply` makes an attempt or a round, and a repeat of it finds the one it made.
use super::{gate, launch::agent_for, of_step, spend};
use crate::err::Res;
use crate::exec::begin::{begin_step, latest, next_attempt};
use crate::exec::ids::{Key, Ref};
use crate::exec::manifest::verify_all;
use crate::exec::policy::{Policy, Role};
use crate::exec::record::{Entry, Step};
use crate::exec::seal;
use crate::exec::status::{Outcome, ProofKind, Status};
use crate::json::*;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision { Proceed, Retry, Fix, Fallback(String), Human(String), Stop(String) }
impl Decision {
    pub fn name(&self) -> &'static str { match self { Decision::Proceed => "proceed", Decision::Retry => "retry", Decision::Fix => "fix", Decision::Fallback(_) => "fallback", Decision::Human(_) => "human", Decision::Stop(_) => "stop" } }
    pub fn why(&self) -> Option<&str> { match self { Decision::Human(w) | Decision::Stop(w) | Decision::Fallback(w) => Some(w), _ => None } }
}
use Decision::*;
/// Another round after this step's: inside `max_rounds`, and the run has tokens.
pub fn room(s: &Step, p: &Policy) -> Result<(), Decision> {
    if s.iteration >= p.max_rounds { return Err(Stop(format!("{} round(s) are used (max_rounds {})", s.iteration + 1, p.max_rounds))); }
    match funded(s, p, Fix) { Fix => Ok(()), d => Err(d) }
}
/// A new launch needs tokens left in the run (the ledger's own reservation is the atomic part; this says why in words).
fn funded(s: &Step, p: &Policy, d: Decision) -> Decision { match spend::check(&s.run_id, p.max_tokens) { Ok(()) => d, Err(w) => Stop(w) } }
fn technical(s: &Step, p: &Policy, role: &Role) -> Decision {
    if !s.free() { return Human("its work is not proved to have stopped: a new attempt could run beside it".into()); }
    let proof = s.proofs.last().map(|x| x.kind);
    if !matches!(proof, Some(ProofKind::NeverStarted | ProofKind::SessionGone)) { return Human(format!("it ended by {proof:?}: a person decides whether to try again")); }
    if s.attempt > p.max_retries { return Stop(format!("{} attempts are used (max_retries {})", s.attempt, p.max_retries)); }
    let (tree, base) = (Path::new(&s.spec.unit.worktree), seal::baseline_of(&s.at()));
    match (base, seal::take(tree, &p.protected, &s.run_id)) {
        (Ok(Some(b)), Ok(now)) => if let Some(why) = seal::changed(&b, &now) { return Human(format!("the failed attempt left the unit changed ({why}): restore it first")); },
        _ => return Human("the unit cannot be compared with its baseline".into()),
    }
    let (now, next) = (agent_for(role, s.attempt), agent_for(role, s.attempt + 1));
    if now == next { return funded(s, p, Retry); }
    let (words, kind) = crate::exec::mark::row_for(&s.at(), s).map(|t| (format!("{} {}", text(t.at("failure")), t.s("msg")), t.t("agent"))).unwrap_or_default();
    if crate::agents::model_refused::read(&kind, &words).is_none() { return Human("the next attempt would change the agent, and its program did not refuse the model".into()); }
    funded(s, p, Fallback(next.unwrap_or_default().to_string()))
}
pub fn decide(s: &Step) -> Decision {
    let (p, role) = match of_step(s) { Ok(x) => x, Err(e) => return Human(e.msg) };
    match (s.status, s.outcome) {
        (Status::Completed, Some(Outcome::Approved)) => gate::check(s).map_or_else(|w| Human(format!("its gate is closed: {w}")), |_| Proceed),
        (Status::Completed, Some(Outcome::ChangesRequired)) => {
            if let Err(e) = verify_all(s) { return Human(format!("its outputs do not verify: {}", e.msg)); }
            match room(s, &p) { Ok(()) => Fix, Err(d) => d }
        }
        (Status::Completed, _) => Human("inconclusive: a person decides".into()),
        (Status::Failed | Status::TimedOut, _) => technical(s, &p, &role),
        (Status::Cancelled, _) => Stop("cancelled".into()),
        (st, _) => Human(format!("{st:?}: not finished, or waiting for a person")),
    }
}
/// Decides again and does it: a retry or fallback is the next attempt; a fix is the next iteration of `redo` (another step of
/// the run) with this step's outputs as inputs. The same call again finds what it made.
pub fn apply(s: &Step, redo: Option<&str>) -> Res<(Decision, Option<Ref>)> {
    let d = decide(s);
    // nothing is made under a policy the human revoked (a launch would refuse it later: the record must not be written first)
    if matches!(d, Retry | Fallback(_) | Fix) { super::authorized(s)?.launchable()?; }
    let at = match &d {
        Retry | Fallback(_) => Some(next_attempt(&s.at())?.at()),
        Fix => {
            let Some(name) = redo else { crate::refuse!("a fix starts another round of a step: say which one (--redo STEP)") };
            Some(next_round(s, name, &s.outputs, None)?)
        }
        _ => None,
    };
    Ok((d, at))
}
/// The next iteration of step `name` in the round of `s`, asked again with `extra` (what this round hands the next: the outputs of the
/// step that asked for changes, a person's feedback, a check's report; an input of the same name is replaced). The contract's own
/// `begin_step` is the compare-and-set: the same call finds the round it made. `pushback`: the count of a human's push-backs the engine is at in the new round. Refused past `max_rounds` or without tokens.
pub fn next_round(s: &Step, name: &str, extra: &[Entry], pushback: Option<u64>) -> Res<Ref> {
    let now = Key::new(&s.run_id, name, s.iteration + 1)?;
    if let Some(made) = latest(&now)? { return Ok(made.at()); }
    let p = super::authorized(s)?.launchable()?;
    if let Err(d) = room(s, &p) { crate::refuse!("no other round: {}", d.why().unwrap_or("not allowed")); }
    let old = latest(&Key::new(&s.run_id, name, s.iteration)?)?.ok_or_else(|| crate::err::Error::refused(format!("no step {name} in round {}", s.iteration)))?;
    let mut spec = old.spec;
    for e in extra { spec.inputs.retain(|i| i.name != e.name); spec.inputs.push(e.clone()); }
    if let Some(n) = pushback { spec.params = json!({ "pushback": n }); } // the engine's own count of a human's push-backs, kept in the round's identity
    p.check_spec(&spec)?;
    Ok(begin_step(&now, spec)?.at())
}
