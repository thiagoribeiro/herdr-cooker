//! The mark that makes a task row one attempt of a step, made in the one write that creates the row: which attempt, and
//! the claim of the launch it was made for. The row is found by it, never by what it holds (a row is not liveness). Sw-core
//! holds it because the row's own creation and start check it (`launch::may_start`).
use crate::exec::ids::{Key, Ref};
use crate::json::*;
use crate::store::tasks::{list, ListOpts, Task};

pub struct Mark { pub at: Ref, pub claim: String }
/// A step's row?
pub fn is(t: &Obj) -> bool { t.at("step").is_object() }
pub fn of(t: &Obj) -> Option<Mark> {
    let m = t.at("step").as_object()?;
    Some(Mark { at: Key { run: m.t("run"), step: m.t("step"), iteration: m.i("iteration") as u32 }.at(m.i("attempt") as u32), claim: m.t("claim") })
}
pub fn json(r: &Ref, claim: &str) -> Value { json!({ "run": r.key.run, "step": r.key.step, "iteration": r.key.iteration, "attempt": r.attempt, "claim": claim }) }
/// The row made for an attempt, if there is one.
pub fn row_of(r: &Ref) -> Option<Task> { list(ListOpts::default()).into_iter().find(|t| of(t).is_some_and(|m| m.at == *r)) }
/// The row of this very launch of the step: the attempt's row whose mark has the step's claim (another launch's row is not it).
pub fn row_for(r: &Ref, s: &crate::exec::record::Step) -> Option<Task> { row_of(r).filter(|t| of(t).is_some_and(|m| s.claim.as_deref() == Some(&m.claim))) }
