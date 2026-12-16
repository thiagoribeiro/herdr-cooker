//! The mark that makes a task row one attempt of a step, made in the one write that creates the row: which attempt, and
//! the claim of the launch it was made for. The row is found by it, never by what it holds (a row is not liveness). Sw-core
//! holds it because the row's own creation and start check it (`launch::may_start`).
use crate::exec::ids::{Key, Ref};
use crate::json::*;
use crate::store::tasks::{list, ListOpts, Task};

pub struct Mark { pub at: Ref, pub claim: String }
/// Where the board keeps, outside the row, which attempt a row is: a step's agent can write its own row's file (its state, its closing note) but not this, so
/// editing the row never makes a step's row a plain one, which the keeper would start with no mount. `@` is no part of a run's name: no run is called this.
fn index(id: &str) -> std::path::PathBuf { super::ids::root().join("@rows").join(id.replace('/', "%2F")) }
fn from(m: &Obj) -> Mark { Mark { at: Key { run: m.t("run"), step: m.t("step"), iteration: m.i("iteration") as u32 }.at(m.i("attempt") as u32), claim: m.t("claim") } }
/// Written once, with the row (by `make_row`), before anything starts it.
pub fn record(id: &str, r: &Ref, claim: &str) -> crate::err::Res<()> { crate::store::files::write_json_durable(&index(id), &json(r, claim)) }
/// What the policy asks of this row's agent (its agent, its limits), kept with the mark: the settings of a step's row are these and nothing the row says, so editing the row raises no limit and changes no agent.
pub fn pin(id: &str, asked: &[(String, Value)]) -> crate::err::Res<()> {
    let mut m = crate::store::files::read_obj(&index(id)).unwrap_or_default();
    m.insert("settings".into(), Value::Object(asked.iter().cloned().collect()));
    crate::store::files::write_json_durable(&index(id), &Value::Object(m))
}
pub fn pinned(t: &Obj) -> Option<Obj> { crate::store::files::read_obj(&index(t.s("id"))).and_then(|m| m.o("settings").cloned()) }
/// The index of a row that has none (a write that failed, or was cut off by a crash, between the row and its index): made from the row's own mark, which
/// holds until its agent runs. Asked before a row is queued, wherever that is (a launch, a recovery), so no agent ever starts on a row without one.
pub fn ensure(t: &Obj) -> crate::err::Res<()> {
    match (index(t.s("id")).exists(), t.at("step").as_object()) { (false, Some(m)) => crate::store::files::write_json_durable(&index(t.s("id")), &json(&from(m).at, &from(m).claim)), _ => Ok(()) }
}
/// A step's row? By the index first (the row's own mark only where there is none: rows made before it).
pub fn is(t: &Obj) -> bool { of(t).is_some() }
pub fn of(t: &Obj) -> Option<Mark> {
    if let Some(m) = crate::store::files::read_obj(&index(t.s("id"))) { return Some(from(&m)); }
    t.at("step").as_object().map(from)
}
pub fn json(r: &Ref, claim: &str) -> Value { json!({ "run": r.key.run, "step": r.key.step, "iteration": r.key.iteration, "attempt": r.attempt, "claim": claim }) }
/// The row made for an attempt, if there is one.
pub fn row_of(r: &Ref) -> Option<Task> { list(ListOpts::default()).into_iter().find(|t| of(t).is_some_and(|m| m.at == *r)) }
/// The row of this very launch of the step: the attempt's row whose mark has the step's claim (another launch's row is not it).
pub fn row_for(r: &Ref, s: &crate::exec::record::Step) -> Option<Task> { row_of(r).filter(|t| of(t).is_some_and(|m| s.claim.as_deref() == Some(&m.claim))) }
