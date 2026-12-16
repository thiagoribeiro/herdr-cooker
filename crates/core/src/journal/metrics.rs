//! `herdr-cooker metrics [--since 7d] [--repo NAME] [--task ID] [--json] [--delete]`: the journal read into small
//! numbers, with no model call: tokens per task and per role, review rounds, and the time from creation to merge split
//! into working and waiting for you. What the journal does not know is `null` / `-`, never 0: a task with no usage
//! event has unknown tokens, a task whose creation or merge is out of the window has no lead time.
use crate::err::Res;
use crate::json::*;
use crate::agents::token_tree::{sum, KEYS};
use crate::store::files::SLOT_STAGES;
use crate::store::settings::values::tokens_say;
use std::collections::BTreeMap;

/// Where a task is, by its stage: the board or its agents at work, or you.
fn waiting(s: &str) -> bool { matches!(s, "asks" | "approval" | "reviewneeds" | "plan" | "stopped" | "failed" | "nosummary" | "pick" | "tried") }
/// Where a stage's time goes: 0 the board's and its agents' work (the stages that hold a slot), 1 waiting for you, 2 in line.
fn bucket(stage: &str) -> usize { if SLOT_STAGES.contains(&stage) { 0 } else if waiting(stage) { 1 } else { 2 } }
fn add(into: &mut Value, u: &Value) { for k in KEYS { into[k] = json!(into.f(k) + u.f(k)); } }
/// A usage with a total, when there is a usage: a role that only made calls has none, which is not 0.
fn with_total(mut u: Value) -> Value { if u.b("requests") { u["total"] = json!(sum(&u)); } u }

/// Whose tokens a usage event counts for: its role, and a task's live summary apart from its delivery's
/// (`summarizer/live`, digest/live.rs).
fn role_key(e: &Value) -> String { if e.s("summary") == "live" { format!("{}/live", e.s("role")) } else { e.t("role") } }
/// One task's events, oldest first, as a row.
fn task_row(id: &str, events: &[&Value]) -> Value {
    let (mut usage, mut by_role, mut seen) = (json!({}), BTreeMap::<String, Value>::new(), false);
    let (mut rounds, mut created, mut merged) = (0, None, None);
    let (mut at, mut stage, mut ms) = (0, "", [0i64; 3]); // working, waiting, in line
    for e in events {
        match e.s("eventType") {
            "usage.observed" => { seen = true; add(&mut usage, e.at("usage")); add(by_role.entry(role_key(e)).or_insert(json!({})), e.at("usage")); }
            "review.completed" => rounds += 1,
            "task.created" => { created = Some(e.i("occurredAt")); at = created.unwrap_or(0); stage = "todo"; }
            "task.merged" => merged = Some(e.i("occurredAt")),
            "task.state_changed" if created.is_some() && merged.is_none() => { ms[bucket(stage)] += e.i("occurredAt") - at; at = e.i("occurredAt"); stage = e.s("to"); }
            _ => {}
        }
    }
    let lead = created.zip(merged);
    if let Some((_, m)) = lead { ms[bucket(stage)] += m - at; }
    let times = |i: usize| lead.map(|_| json!(ms[i].max(0)));
    json!({ "id": id, "repo": events.first().map(|e| e.at("repo").clone()).unwrap_or(Value::Null),
        "tokens": seen.then(|| with_total(usage)), "byRole": by_role.into_iter().map(|(k, v)| (k, with_total(v))).collect::<Obj>(), "reviewRounds": rounds, "merged": merged.is_some(),
        "leadMs": lead.map(|(c, m)| (m - c).max(0)), "workingMs": times(0), "waitingForHumanMs": times(1), "queuedMs": times(2) })
}
/// The Watcher's cost against the agents' working time: how many model calls it made, how many looks they covered,
/// how many looks were answered from the agents' conversations instead, per hour the agents worked. Per-hour figures
/// are null with no working time, never 0. Only for the whole journal: its events belong to no task or repo.
fn watcher(events: &[&Value], tasks: &[Value]) -> Value {
    let of = |ty: &'static str| events.iter().filter(move |e| e.s("eventType") == ty);
    let (calls, looks, skipped) = (of("watcher.called").count() as i64, of("watcher.called").map(|e| e.i("looks")).sum::<i64>(), of("watcher.skipped").map(|e| e.i("looks")).sum::<i64>());
    // Time in the stages that hold a slot: it includes the board's own check and merge, so it is more than the agents' own.
    let hours = tasks.iter().filter_map(|t| t.at("workingMs").as_i64()).sum::<i64>() as f64 / 3_600_000.0;
    let per = |n: i64| (hours > 0.0).then(|| (n as f64 / hours * 10.0).round() / 10.0);
    json!({ "calls": calls, "looks": looks, "skipped": skipped, "agentHours": (hours * 100.0).round() / 100.0, "callsPerAgentHour": per(calls), "looksPerAgentHour": per(looks) })
}
/// The report over the journal since `from` (ms; 0 is all).
pub fn report(from: i64, repo: &str, task: &str) -> Value {
    let (events, bad) = super::read();
    let keep: Vec<&Value> = events.iter().filter(|e| e.i("occurredAt") >= from && (repo.is_empty() || e.s("repo") == repo || e.s("taskId").starts_with(&format!("{repo}/"))) && (task.is_empty() || e.s("taskId") == task)).collect();
    let mut by_task: BTreeMap<&str, Vec<&Value>> = BTreeMap::new();
    let mut roles = BTreeMap::<String, Value>::new();
    for e in &keep {
        if !e.b("taskId") { let r = roles.entry(e.t("role")).or_insert(json!({}));
            if e.s("eventType") == "usage.observed" { add(r, e.at("usage")); } else if e.s("eventType").ends_with(".called") { r["calls"] = json!(r.i("calls") + 1); }
            continue;
        }
        by_task.entry(e.s("taskId")).or_default().push(e);
    }
    let mut tasks = vec![];
    for (id, mut evs) in by_task {
        evs.sort_by_key(|e| e.i("occurredAt"));
        let row = task_row(id, &evs);
        for (r, u) in row.at("byRole").as_object().into_iter().flatten() { add(roles.entry(r.clone()).or_insert(json!({})), u); }
        tasks.push(row);
    }
    let measured = tasks.iter().filter(|t| t.b("tokens")).count();
    json!({ "since": from, "events": keep.len(), "unreadLines": bad, "tasks": tasks, "tasksWithTokens": measured, "watcher": if repo.is_empty() && task.is_empty() { watcher(&keep, &tasks) } else { Value::Null },
        "roles": roles.into_iter().map(|(k, v)| (k, with_total(v))).collect::<Obj>(), "context": super::context::report(&keep) })
}
fn ago(ms: &Value) -> String {
    let Some(m) = ms.as_i64() else { return "-".into() };
    let s = m / 1000;
    if s >= 3600 { format!("{}h{:02}m", s / 3600, s % 3600 / 60) } else if s >= 60 { format!("{}m{:02}s", s / 60, s % 60) } else { format!("{s}s") }
}
fn toks(u: &Value) -> String { if u.at("total").is_null() { "-".into() } else { tokens_say(u.f("total")) } }
/// What a person reads.
pub fn say(r: &Value) -> String {
    let span = if r.i("since") == 0 { "ever".to_string() } else { format!("since {}", crate::clock::iso(r.i("since"))) };
    let mut l = vec![format!("Board metrics {span}: {} events{}.", r.i("events"), if r.i("unreadLines") > 0 { format!(", {} lines unreadable", r.i("unreadLines")) } else { String::new() })];
    if r.at("tasks").as_array().is_none_or(|t| t.is_empty()) && r.at("roles").as_object().is_none_or(|o| o.is_empty()) && r.at("context").is_null() { l.push("Nothing journaled yet. `-` is unknown, never zero.".into()); return l.join("\n"); }
    l.push(format!("{:<14} {:>9} {:>7} {:>9} {:>9} {:>9} {:>9}", "task", "tokens", "reviews", "lead", "working", "waiting", "in line"));
    for t in r.at("tasks").as_array().into_iter().flatten() {
        l.push(format!("{:<14} {:>9} {:>7} {:>9} {:>9} {:>9} {:>9}", t.s("id"), toks(t.at("tokens")), t.i("reviewRounds"), ago(t.at("leadMs")), ago(t.at("workingMs")), ago(t.at("waitingForHumanMs")), ago(t.at("queuedMs"))));
    }
    l.push(format!("Tokens measured for {} of {} tasks; the others are unknown.", r.i("tasksWithTokens"), r.arr("tasks").len()));
    if r.at("watcher").is_object() {
        let w = r.at("watcher");
        let per = |k: &str| if w.at(k).is_null() { "-".into() } else { w.t(k) };
        l.push(format!("Watcher: {} calls for {} looks, {} more answered from the agents' conversations; {} calls and {} looks per agent-hour ({}h of work).", w.i("calls"), w.i("looks"), w.i("skipped"), per("callsPerAgentHour"), per("looksPerAgentHour"), w.t("agentHours")));
    }
    l.push("By role:".into());
    for (k, u) in r.at("roles").as_object().into_iter().flatten() {
        let calls = if u.b("calls") { format!(", {} calls", u.i("calls")) } else { String::new() };
        l.push(format!("  {k:<12} {:>9}  ({} new, {} cache read, {} written, {} out{calls})", toks(u), tokens_say(u.f("input")), tokens_say(u.f("cacheRead")), tokens_say(u.f("cacheWrite")), tokens_say(u.f("output"))));
    }
    l.extend(super::context::say(r.at("context")));
    l.join("\n")
}
/// The command: `delete` removes the journal; the rest reads it.
pub fn command(since: &str, repo: &str, task: &str, delete: bool) -> Res<(Value, String)> {
    if delete { super::delete()?; return Ok((json!({ "deleted": true }), "The journal is deleted.".into())); }
    let task = if task.is_empty() { String::new() } else { crate::store::tasks::find(task).map(|t| t.t("id")).unwrap_or_else(|_| task.to_string()) };
    let repo = crate::store::keys::repo_keys().iter().find(|(_, k)| k.eq_ignore_ascii_case(repo)).map(|(r, _)| r.clone()).unwrap_or_else(|| repo.to_string());
    let r = report(crate::agents::models::stats::since_of(if since.is_empty() { "7d" } else { since })?, &repo, &task);
    let said = say(&r);
    Ok((r, said))
}
