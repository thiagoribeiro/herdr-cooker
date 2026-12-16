//! A task's events, read off the change to its record: the one way a task changes (store/tasks.rs `update_wait`)
//! marks the task before and hands the mark and the task after here, under the task's own lock. So an event is
//! written once whichever process made the change, and the tokens are the counters' growth since the last write
//! (limits/spent.rs, digest/run.rs): a counter read twice adds nothing, one that began again adds only its new part.
use super::event;
use crate::json::*;

pub use crate::agents::token_tree::KEYS;
const DIGEST: [&str; 5] = ["input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens", "output_tokens", "calls"];
type Count = [f64; 5];

/// What a task was before a change, as much of it as its events are read from.
pub struct Mark { pub stage: String, reviews: usize, approved: bool, merged: bool, spent: Vec<(String, Count)>, digest: Count, live: Count,
    typed_n: i64, turn_open: bool, handled_at: i64, handovers: usize, plan_approved: bool, blocked_at: i64, failure_at: i64 }
pub fn count(v: &Value, keys: &[&str; 5]) -> Count { keys.map(|k| v.f(k)) }
/// What each role has used on the task, as limits/spent.rs keeps it: the role of a conversation is the one it was
/// started for, whoever asks for the count.
fn by_role(t: &Obj) -> impl Iterator<Item = (&String, &Value)> { t.at("spent").o("byRole").into_iter().flatten() }
pub fn mark(t: &Obj) -> Mark {
    Mark { stage: t.t("stage"), reviews: t.arr("reviews").len(), approved: t.at("mergeIntent").is_object(), merged: t.b("mergedAt"),
        spent: by_role(t).map(|(r, m)| (r.clone(), count(m, &KEYS))).collect(), digest: count(t.at("digestUsage"), &DIGEST), live: count(t.at("liveUsage"), &DIGEST),
        typed_n: t.at("typedIn").i("n"), turn_open: t.b("turnOpen"), handled_at: t.at("handled").i("at"), handovers: t.arr("handovers").len(),
        plan_approved: t.at("plan").b("approvedAt"), blocked_at: t.at("blocked").i("at"), failure_at: t.at("failure").i("at") }
}
/// Whether the change from `was` to `t` is one a live summary is made again for (digest/live.rs): a turn's end, a
/// check's end, a review, a turn you typed. Tokens, a state's flaps and the summary's own writes are none.
pub fn significant(was: &Mark, t: &Obj) -> bool {
    t.at("handled").i("at") != was.handled_at || (was.stage == "checking" && t.s("stage") != "checking")
        || t.arr("reviews").len() > was.reviews || t.at("typedIn").i("n") > was.typed_n
}
/// The tokens used since `was`, by kind; None when nothing grew.
pub fn grown(now: Count, was: Count) -> Option<Value> {
    let d: Vec<f64> = now.iter().zip(was).map(|(n, w)| (n - w).max(0.0)).collect();
    d.iter().any(|x| *x > 0.0).then(|| Value::Object(KEYS.iter().zip(d).map(|(k, x)| (k.to_string(), json!(x))).collect()))
}
fn used(t: &Obj, role: &str, model: &str, usage: Value) -> Value {
    let mut f = json!({ "role": role, "usage": usage });
    if !model.is_empty() { f["model"] = json!(model); }
    event("usage.observed", Some(t), f)
}
fn worker(t: &Obj, kind: &str, more: Value) -> Value {
    let mut f = json!({ "role": "worker" });
    if t.b("model") { f["model"] = t.at("model").clone(); }
    if let Value::Object(m) = more { for (k, v) in m { f[k] = v; } }
    event(kind, Some(t), f)
}
/// Where a check that ended went: on means it passed, back to the agent or wrong that it did not.
fn check_outcome(to: &str) -> Value {
    match to { "pushing" | "reviewing" | "reviewneeds" | "approval" | "merging" | "done" | "pick" => json!("pass"), "working" | "failed" => json!("fail"), _ => Value::Null }
}
/// The events of the change from `was` to `t`, oldest first.
pub fn changes(was: &Mark, t: &Obj) -> Vec<Value> {
    let mut out = vec![];
    let to = t.s("stage");
    if to != was.stage {
        let from = was.stage.as_str();
        out.push(event("task.state_changed", Some(t), json!({ "from": from, "to": to })));
        if from == "todo" { out.push(event("task.delegated", Some(t), json!({ "role": "board" }))); }
        if from == "working" { out.push(worker(t, "agent.turn_ended", json!({}))); }
        if from == "checking" { out.push(event("check.completed", Some(t), json!({ "role": "board", "outcome": check_outcome(to) }))); }
    }
    // A turn begins: started by the board, or typed in the agent's own box (`outside`), also in a task already working.
    if to == "working" && (to != was.stage || (!was.turn_open && t.b("turnOpen") && t.s("turnBy") == "typed")) {
        out.push(worker(t, "agent.started", json!({ "by": if t.s("turnBy") == "typed" { "outside" } else { "board" } })));
    }
    let typed = t.at("typedIn");
    let new = (typed.i("n") - was.typed_n).max(0) as usize;
    for b in typed.arr("batch").iter().skip(typed.arr("batch").len().saturating_sub(new)) { out.push(event("human.intervened", Some(t), json!({ "role": "human", "by": b.at("by"), "at": b.at("at") }))); }
    if t.at("handled").i("at") != was.handled_at && t.at("handled").i("commits") > 0 { out.push(worker(t, "agent.committed", json!({ "commits": t.at("handled").i("commits") }))); }
    for h in t.arr("handovers").iter().skip(was.handovers) { out.push(event("agent.fallback", Some(t), json!({ "role": h.at("role"), "from": h.at("from"), "to": h.at("to") }))); }
    if !was.plan_approved && t.at("plan").b("approvedAt") { out.push(event("plan.approved", Some(t), json!({ "role": t.at("plan").at("approvedBy") }))); }
    if t.at("blocked").i("at") > was.blocked_at { out.push(event("decision.requested", Some(t), json!({ "role": "worker", "kind": t.at("blocked").at("kind") }))); }
    let f = t.at("failure");
    if f.i("at") > was.failure_at { out.push(if f.s("stage") == "agent" { worker(t, "agent.error", json!({})) } else { event("task.error", Some(t), json!({ "role": "board", "stage": f.at("stage") })) }); }
    for r in t.arr("reviews").iter().skip(was.reviews) {
        let outcome = if r.b("error") { "error" } else if r.at("pass") == &json!(true) || r.at("recommend") == &json!(true) { "pass" } else { "fail" };
        out.push(event("review.completed", Some(t), json!({ "role": "reviewer", "round": r.at("round"), "outcome": outcome })));
    }
    if !was.approved && t.at("mergeIntent").is_object() { out.push(event("human.approved", Some(t), json!({ "role": if t.at("mergeIntent").b("auto") { "board" } else { "human" } }))); }
    if !was.merged && t.b("mergedAt") { out.push(event("task.merged", Some(t), json!({}))); }
    for (role, m) in by_role(t) {
        let before = was.spent.iter().find(|(r, _)| r == role).map(|(_, c)| *c).unwrap_or_default();
        if let Some(u) = grown(count(m, &KEYS), before) { out.push(used(t, role, if role == "worker" { t.s("model") } else { "" }, u)); }
    }
    if let Some(u) = grown(count(t.at("digestUsage"), &DIGEST), was.digest) { out.push(used(t, "summarizer", "", u)); }
    if let Some(u) = grown(count(t.at("liveUsage"), &DIGEST), was.live) { let mut e = used(t, "summarizer", "", u); e["summary"] = json!("live"); out.push(e); }
    out
}
