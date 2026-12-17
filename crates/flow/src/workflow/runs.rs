//! What a board shows of workflows: the runs there are (the folders of `workflow::root()`), each as the one projection (`project.rs`)
//! with what a person needs beside it (the model of an attempt, which actions are open now, the object a decision would be about, the
//! evidence of a round waiting for a person), and what can be started (the catalog, the authorized policies that fit each workflow).
//! Read, never stored; a run that cannot be read is `unknown` with the reason, never left out.
use super::catalog;
use super::engine::Engine;
use super::project::{load, project};
use super::{control, decide, target};
use crate::exec::policy;
use crate::json::*;
use std::path::Path;

/// How many runs a read shows (each asks the engine once).
const SHOWN: usize = 12;
/// The runs, newest first.
pub fn runs() -> Vec<String> {
    let mut out: Vec<(i64, String)> = std::fs::read_dir(super::root()).into_iter().flatten().flatten()
        .filter(|e| e.path().join("start.json").is_file()).filter_map(|e| e.file_name().into_string().ok())
        .map(|run| (crate::exec::record::run(&run).ok().flatten().map_or(0, |r| r.created_at), run)).collect();
    out.sort_by(|a, b| b.cmp(a));
    out.into_iter().map(|(_, run)| run).collect()
}
/// A name for the next run of a workflow: `NAME-n`, the first n with no run of that name.
pub fn next_name(workflow: &str) -> String {
    (1..).map(|n| format!("{workflow}-{n}")).find(|run| super::dir(run).is_ok_and(|d| !d.exists())).unwrap_or_default()
}
/// What a person may do with a run in this state: what may be decided (`decide::open`, the guards' own table), and a stop for a run not at its end.
fn actions(state: &str) -> Vec<&'static str> {
    let stop = matches!(state, "waiting_human" | "changes_required" | "queued" | "running" | "needs_you" | "requires_intervention" | "unknown");
    decide::open(state).iter().copied().chain(stop.then_some("cancel")).collect()
}
/// A step may be tried again when it failed (or the engine failed what the Cooker approved) and the run is at rest.
fn retryable(state: &str, step: &Value) -> bool {
    control::retry_open(state) && (matches!(step.s("cooker"), "failed" | "inconclusive" | "needs_you") || (step.s("cooker") == "planned" && step.i("attempt") > 1) || (step.s("engine") == "failed" && step.s("cooker") == "approved"))
}
/// The agent an attempt runs on: the policy's, by attempt (`agents[min(n-1, last)]`); `unknown` when the policy names none.
fn model(p: &Option<policy::Policy>, role: &str, attempt: u64) -> String {
    p.as_ref().and_then(|p| p.roles.get(role)).and_then(|r| r.agents.get((attempt.max(1) as usize - 1).min(r.agents.len().saturating_sub(1)))).cloned().unwrap_or_else(|| "unknown".into())
}
/// One run as a board shows it: never an error (a run that cannot be read says why, as `unknown`).
pub fn view(run: &str, eng: &dyn Engine) -> Value {
    let unknown = |why: String| json!({ "run": run, "state": "unknown", "why": why });
    let (st, dag) = match load(run) { Ok(x) => x, Err(e) => return unknown(e.msg) };
    let mut v = match project(&st, &dag, eng) { Ok(v) => v, Err(e) => return unknown(e.msg) };
    let (policy, state) = (policy::get(&st.policy_hash).ok().map(|a| a.policy), v.s("state").to_string());
    for a in v["attempts"].as_array_mut().into_iter().flatten() { let m = model(&policy, a.s("role"), a.i("attempt") as u64); a["model"] = json!(m); }
    let round = v.i("round") as u32;
    for s in v["steps"].as_array_mut().into_iter().flatten() { s["attempt"] = json!(target::attempt_of(run, &dag, s.s("step"), round).unwrap_or(0)); let r = retryable(&state, s); s["retry"] = json!(r); }
    v["actions"] = json!(actions(&state));
    v["definition"] = json!(st.definition);
    v["policy"] = json!(st.policy_hash);
    v["unit"] = json!(st.unit);
    if state == "waiting_human" { v["evidence"] = json!(decide::evidence(&st, &dag, round).err()); } // null: open
    // the object a decision on the round would be about, as it is now: what the question is bound to
    if !v.at("actions").as_array().is_none_or(|a| a.is_empty()) || v.at("steps").as_array().is_some_and(|s| s.iter().any(|x| x.b("retry"))) {
        v["target"] = target::of(&st, &dag, "").map_or(Value::Null, |t| json!({ "round": t.round, "attempt": t.attempt, "seen": t.seen }));
    }
    v
}
/// What the board offers to start: each workflow of the catalog (the user's, and the repo's) with the authorized, not revoked policies
/// that fit its roles. A workflow of the repo that is not trusted is listed, with `trusted: false`: it cannot be started.
pub fn choices(repo: &Path) -> Value {
    let policies: Vec<_> = policy::list().into_iter().filter(|(_, a)| !a.revoked).collect();
    let mut list = catalog::list(repo);
    for w in list.iter_mut().filter(|w| !w.b("invalid")) {
        let Some(entry) = catalog::Origin::of(w.s("from")).and_then(|o| catalog::load(o, repo, w.s("name"))).ok() else { continue };
        w["policies"] = json!(policies.iter().filter(|(_, a)| super::start::fit(&entry, &a.policy).is_ok()).map(|(h, _)| h).collect::<Vec<_>>());
        w["run"] = json!(next_name(w.s("name")));
        w["files"] = json!(entry.files); // every file's hash, prompts too (`hash` is the dag and the checks only): what a question about starting is bound to
    }
    json!(list)
}
/// The newest runs (as many as a screen can hold) as `view` shows them, and the choices: one read for a board's loader.
pub fn read(repo: &Path) -> (Vec<Value>, Value) {
    let eng = super::dagu::engine_or_missing();
    (runs().into_iter().take(SHOWN).map(|r| view(&r, &*eng)).collect(), choices(repo))
}
/// Words a person typed, as the file the commands take (`--intent`, `--feedback`: both are kept by hash, so it is gone after).
pub fn with_words<T>(words: &str, then: impl FnOnce(&Path) -> crate::err::Res<T>) -> crate::err::Res<T> {
    let f = crate::temp::root().join(format!("herdr-cooker-words-{}.md", crate::util::random_hex(8)));
    std::fs::write(&f, words)?;
    let out = then(&f);
    let _ = std::fs::remove_file(&f);
    out
}
/// Starts a run of a workflow the person was shown (`definition` is the `files` hash they were shown, every file of it; another one refuses), with the policy they
/// picked and their words as its intent: `start::start`, with all its guards (trust, authorization, fit, an id that is not another run's).
pub fn start_typed(eng: &dyn Engine, a: &super::start::Asked, definition: &str, words: &str) -> crate::err::Res<Value> {
    let e = catalog::load(a.from, a.repo, a.name)?;
    if e.files != definition { crate::refuse!("the {} workflow `{}` changed after you were asked: nothing was started; look at it again", a.from.name(), a.name); }
    with_words(words, |f| super::start::start(eng, &super::start::Asked { intent: f, ..*a }))
}
