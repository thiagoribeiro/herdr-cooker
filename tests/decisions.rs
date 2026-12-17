//! A decision delegated by a mandate (docs/decisions.md): with autopilot off, a plan or a delivery that waits reaches only
//! the coordinator the human named, once for each plan or commit, behind the human's own words and never in the middle
//! of a turn; what the board writes is data, and the coordinator acts on it once, as its mandate allows.
use crate::common;
use common::pilot::*;
use common::*;
use serde_json::json;
use sw::coordinator::co::Co;
use sw::json::*;
use sw::store::tasks::{update, Change};

mod failed;
mod fence;
mod mandates;
mod real;
mod wake;

pub fn set(id: &str, f: impl Fn(&mut Obj)) { update(id, |t| { f(t); Ok(Change::Write) }).unwrap(); }
/// The task has a plan written that waits for its yes.
pub fn plan_ready(id: &str, plan: &str) {
    set(id, |t| { t.put("stage", "plan"); t.put("plan", json!({ "asked": 1 })); });
    sw::plan::write_plan(&task(id), plan).unwrap();
}
/// The task finished, was reviewed at `head` and waits for its yes.
pub fn delivery_ready(id: &str, head: &str) { set(id, |t| { t.put("stage", "approval"); t.put("reviewedHead", head); t.put("failure", Value::Null); }); }
/// The task's agent asks a question.
pub fn asks(id: &str, question: &str) { set(id, |t| { t.put("stage", "asks"); t.put("kind", "question"); t.put("msg", question); }); }
/// What the keeper does for decisions: housekeeping's pass, then the pump and its jobs.
pub fn beat(w: &World) {
    sw::coordinator::decide::pass(&sw::store::tasks::list(Default::default()), &w.socket);
    for co in sw::coordinator::state::all(&w.socket) { sw::coordinator::pump::tick(&co); }
    drain();
}
pub fn mandate(args: &[&str]) -> String { let mut a = vec!["mandate", "add"]; a.extend_from_slice(args); ok(&a) }
/// A mandate for tasks 1 to 9 of `proj` with every right, for the project coordinator.
pub fn all_rights(w: &World) -> Co { mandate(&["--project", "proj", "--tasks", "proj/1-9", "--rights", "approve_plan,approve_delivery,correct"]); proj(w) }
/// The coordinator stays in its turn after a message goes in.
pub fn working(w: &World) { w.script(json!({ "coordinator": [{ "status": "working" }, { "status": "working" }, { "status": "working" }, { "status": "working" }] })); }
pub fn decisions(co: &Co) -> Vec<Value> { sw::coordinator::decide_queue::of(co) }
pub fn state_of(co: &Co, id: &str) -> String { decisions(co).iter().filter(|i| i.s("task") == id).map(|i| i.t("state")).last().unwrap_or_default() }
pub fn said(w: &World, co: &Co) -> Vec<String> { prompts_of(w, co).into_iter().filter(|p| p.starts_with("Board decision:")).collect() }
/// The decision turn's pane is the caller's.
pub fn in_turn(w: &World, co: &Co) { in_pane(w, &pane_of(co)); assert!(sw::coordinator::decide_turn::decision_turn(co).is_some(), "not in a decision turn"); }
