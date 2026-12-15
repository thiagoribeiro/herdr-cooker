//! What the step tests share: a prepared unit (a worktree of the world's repo on its own branch), a planned step on it, the
//! scripted agent's answer for an attempt (its result and outputs, written where the rules say), and a step started.
use super::exec::{key, refs};
use super::{git, World};
use serde_json::{json, Value};
use sw::json::*;
use sw::exec::begin::{begin_step, create_run};
use sw::exec::ids::Ref;
use sw::exec::record::{self, Spec, Step, Unit};
use sw::step::{mark, result};

/// The unit `id`, prepared: a worktree of the world's repo on `work/<id>`, as its caller makes it before a step starts.
pub fn unit(w: &World, id: &str) -> Unit {
    let dir = w.base.join("units").join(id);
    let u = Unit { id: id.into(), branch: format!("work/{id}"), worktree: dir.display().to_string() };
    if !dir.exists() { git(&w.root, &["worktree", "add", "-q", "-b", &u.branch, &u.worktree]); }
    u
}
pub fn spec(u: &Unit, outputs: &[&str]) -> Spec { Spec { role: "implementer".into(), unit: u.clone(), writes: true, params: json!({}), inputs: vec![], outputs: outputs.iter().map(|s| s.to_string()).collect() } }
/// Step `name` of run `r1`, planned (attempt 1) on the unit.
pub fn planned(u: &Unit, name: &str, outputs: &[&str]) -> Step { create_run("r1", refs()).unwrap(); begin_step(&key(name), spec(u, outputs)).unwrap() }
pub fn envelope(s: &Step, outcome: &str) -> Value { json!({ "schema_version": 1, "run_id": s.run_id, "step_id": s.step_id, "iteration": s.iteration, "attempt": s.attempt, "identity_hash": s.identity_hash, "outcome": outcome }) }
/// The scripted agent's turn: its result for this attempt and its outputs, written where its rules say, then its note.
pub fn answers(s: &Step, outcome: &str, outputs: &[(&str, &str)]) -> Value { answers_with(s, &envelope(s, outcome).to_string(), outputs) }
pub fn answers_with(s: &Step, result_json: &str, outputs: &[(&str, &str)]) -> Value {
    let dir = result::dir(&s.at());
    let mut files = serde_json::Map::new();
    files.insert(format!("{dir}/result.json"), json!(result_json));
    for (n, body) in outputs { files.insert(format!("{dir}/{n}"), json!(body)); }
    json!({ "files": files, "note": "Step done." })
}
/// The step started with a prompt; the row that is its agent's.
pub fn start(w: &World, r: &Ref) -> String { sw::step::start::start(&w.root, r, "Do the step.").unwrap().t("id") }
pub fn row(r: &Ref) -> sw::json::Obj { mark::row_of(r).unwrap_or_else(|| panic!("no row for {r:?}")) }
pub fn now(r: &Ref) -> Step { record::must(r).unwrap() }
pub fn head(u: &Unit) -> String { git(std::path::Path::new(&u.worktree), &["rev-parse", "HEAD"]) }
