//! What the step tests share: a prepared unit (a worktree of the world's repo on its own branch), a planned step on it, the
//! scripted agent's answer for an attempt (its result and outputs, written where the rules say), and a step started.
use super::exec::refs;
use super::{git, World};
use serde_json::{json, Value};
use sw::json::*;
use sw::exec::begin::{begin_step, create_run};
use sw::exec::ids::Ref;
use sw::exec::record::{self, Spec, Step, Unit};
use sw::step::result;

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
pub fn now(r: &Ref) -> Step { record::must(r).unwrap() }
pub fn head(u: &Unit) -> String { git(std::path::Path::new(&u.worktree), &["rev-parse", "HEAD"]) }
/// Jobs asked for and not run yet.
pub fn pending() -> usize { sw::runner::JOBS.with(|j| j.borrow().len()) }
/// How many rows the attempt has.
pub fn rows_of(r: &Ref) -> usize { sw::store::tasks::list(Default::default()).iter().filter(|t| sw::step::mark::of(t).is_some_and(|m| m.at == *r)).count() }
pub fn settle_row(id: &str) -> Obj { super::settle(id) }
/// A step whose agent is at work (its turn never ends), settled to `running`.
pub fn working(w: &World, name: &str, u: &Unit) -> (Ref, String) {
    let s = planned(u, name, &[]);
    w.script(json!({ "worker": [{ "status": "working" }] }));
    let id = start(w, &s.at());
    settle_row(&id);
    (s.at(), id)
}
/// The agent in `pane` has `status` again each time the code waits (the clock stands still and `meanwhile` is what happens): an agent
/// that does not rest when it is interrupted, or one that is at work again.
pub fn status_at_each_wait(w: &World, pane: &str, status: &str) {
    sw::clock::set(Some(sw::clock::now()));
    let (fake, pane, status) = (w.fake.clone(), pane.to_string(), status.to_string());
    sw::clock::meanwhile(move || { let mut st = fake.st.borrow_mut(); for p in st["panes"].as_array_mut().unwrap() { if p.s("pane_id") == pane && p.at("agent").is_object() { p["agent"]["status"] = json!(status); } } });
}

// What the policy tests share: a policy the human authorized (by its hash), a step planned under it, and a file of the unit's tree.
/// The hash of `policy`, authorized as `policy authorize` would.
/// A policy authorized (schema 1) with these roles, and the fields of `extra` (`protected`, `max_retries`, `max_tokens`, …) beside them.
pub fn policy_of(roles: Value, extra: Value) -> String {
    let mut p = json!({ "schema_version": 1, "roles": roles });
    for (k, v) in extra.as_object().into_iter().flatten() { p[k] = v.clone(); }
    authorized(p)
}
pub fn authorized(policy: Value) -> String { super::exec::authorize(&policy.to_string()) }
/// The spec of a step of `role` on unit `u`: what it reads (the outputs of steps before it) and what it declares.
pub fn spec_of(u: &Unit, role: &str, writes: bool, inputs: Vec<record::Entry>, outputs: &[&str]) -> Spec {
    Spec { role: role.into(), unit: u.clone(), writes, params: json!({}), inputs, outputs: outputs.iter().map(|s| s.to_string()).collect() }
}
/// Step `name` of run `r1` under the policy `hash`, planned (attempt 1).
pub fn planned_under(hash: &str, name: &str, s: Spec) -> Step { planned_in("r1", hash, name, s) }
pub fn planned_in(run: &str, hash: &str, name: &str, s: Spec) -> Step { create_run(run, super::exec::refs_with(hash)).unwrap(); begin_step(&sw::exec::ids::Key::new(run, name, 0).unwrap(), s).unwrap() }
/// A file of the unit's worktree, written (its folders made).
pub fn put(u: &Unit, rel: &str, body: &str) {
    let f = std::path::Path::new(&u.worktree).join(rel);
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(f, body).unwrap();
}
/// Everything in the unit's worktree committed (what a person leaves before a run).
pub fn commit(u: &Unit, msg: &str) { git(std::path::Path::new(&u.worktree), &["add", "-A"]); git(std::path::Path::new(&u.worktree), &["commit", "-q", "--allow-empty", "-m", msg]); }
pub fn repo_name(w: &World) -> String { sw::store::repos::repo_of(&w.root).unwrap().0 }
pub use super::exec::key;
/// What the board is told of the installed claude (its answer to `--version`, kept in the data folder for ten minutes): "" for none.
pub fn claude_is(version: &str) {
    sw::store::files::write_json(&sw::store::files::data_dir().join("versions.json"), &serde_json::json!({ "claude": { "v": version, "at": sw::clock::now(), "found": !version.is_empty() } })).unwrap();
}
