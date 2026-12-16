//! Per-message context captured at enqueue, carried inline and hidden from chat. Task results stay separate from live state.
mod delta;
mod minimal;
pub use delta::{delivered, resync, rule};
use super::{co::Co, state::{get, change}};
use crate::json::*;
use crate::store::tasks::{find, list, ListOpts};
pub const OPEN: &str = "\n\n<herdr-cooker-context>\n";
pub const CLOSE: &str = "\n</herdr-cooker-context>";
const OLD_OPEN: &str = "\n\n<herdr-board-context>\n";
const OLD_CLOSE: &str = "\n</herdr-board-context>";
/// Resolve only explicit identifiers and the selected task. Never guess a task from a common word in its title.
pub fn relevant(text: &str, selected: &str) -> Vec<Obj> {
    let mut ids = vec![];
    if !selected.is_empty() { ids.push(selected.to_string()); }
    for word in text.split_whitespace().map(|s| s.trim_matches(|c: char| !c.is_alphanumeric() && c != '-' && c != '/' && c != ':')) {
        if (word.contains('/') || word.contains('-')) && word.chars().last().is_some_and(|c| c.is_ascii_digit()) {
            if let Ok(t) = find(word) { if !ids.contains(&t.t("id")) { ids.push(t.t("id")); } }
        }
    }
    ids.iter().filter_map(|id| find(id).ok()).collect()
}
/// A setting of this coordinator's, as it is now.
pub(in crate::coordinator) fn setting(co: &Co, name: &str) -> Option<Value> {
    use crate::store::settings::{coord::Coord, lookup::{lookup, Scope}, places::yours};
    lookup(name, &Scope::coord(Coord::of(&co.settings_key())), &yours()).ok().map(|f| f.value)
}
/// `coordinator.contextMode`: legacy, minimal or delta.
pub(super) fn mode(co: &Co) -> String { setting(co, "coordinator.contextMode").map(|v| text(&v)).unwrap_or_default() }
/// What is kept of the request when it is queued. The model's view (minimal, delta) is made once, when the message is
/// sent (`wrap`), from the board as it is then: only the ids are kept here, not the snapshots that would be thrown away.
pub fn capture(co: &Co, where_: &Value, text: &str, sender: &Value) -> Value {
    let lean = ["minimal", "delta"].contains(&mode(co).as_str());
    json!({ "capturedAt": crate::clock::now(), "repo": where_.at("repo"), "root": where_.at("root"),
        "selectedTask": where_.at("task"), "delegate": where_.at("delegate"), "sender": sender,
        "tasks": relevant(text, where_.s("task")).iter().map(|t| if lean { json!({ "id": t.at("id") }) } else { crate::task_status::snapshot(t) }).collect::<Vec<_>>() })
}
/// The words of `message` with its head (the intro or news, rules_news.rs) and its context block; each part is measured.
pub fn wrap(co: &Co, message: &Value, head: Option<String>) -> String {
    let (said, rules) = (message.s("text"), head.as_deref().unwrap_or(""));
    let words = super::rules_news::with_head(head.as_deref(), said, super::decide_queue::board_words(message));
    let measure = |ctx: &Value| if crate::journal::context::enabled() {
        let part = |k: &str| if ctx.at(k).is_null() { String::new() } else { ctx[k].to_string() };
        crate::journal::context::composed("coordinator", None, &[("rules", rules), ("user", said), ("snapshot", &part("tasks")), ("memory", &part("memory")), ("budget", &part("sharedBudget"))]);
    };
    if setting(co, "coordinator.context") == Some(json!(false)) { measure(&Value::Null); return words; }
    let mut ctx = if message.at("context").is_object() { message.at("context").clone() } else { capture(co, message.at("where"), message.s("said"), message.at("sender")) };
    ctx["requestId"] = message.at("id").clone();
    let budget = crate::budget::view::snapshot(&crate::budget::admission::coordinator_owner(co), co.repo().unwrap_or(""));
    if budget.is_object() { ctx["sharedBudget"] = budget; }
    if let Some(c) = get(co) {
        if c.at("memory").is_object() { ctx["memory"] = c.at("memory").clone(); }
        let current = c.b("contextSession") && c.s("contextSession") == c.s("session");
        ctx["contextTokens"] = if current { c.at("contextTokens").clone() } else { Value::Null };
        ctx["checkpointSuggested"] = json!(super::checkpoint::over(co, &c));
    }
    match mode(co).as_str() {
        "minimal" => minimal::view(&mut ctx),
        "delta" => { let tokens = ctx.f("contextTokens"); minimal::view(&mut ctx); delta::apply(co, &mut ctx, tokens); }
        _ if ctx.to_string().len() > 48000 => {
            for task in ctx["tasks"].as_array_mut().into_iter().flatten().filter_map(Value::as_object_mut) { crate::task_status::drop_summary(task); }
            ctx["detailsAvailable"] = json!("Use status/summary for selected ids; original requirements are in details");
        }
        _ => {}
    }
    measure(&ctx);
    format!("{words}{OPEN}{ctx}{CLOSE}")
}
/// The human's words without the context block: this version's, or one an older version (herdr-board) attached.
pub fn bare(s: &str) -> String {
    for (open, close) in [(OPEN, CLOSE), (OLD_OPEN, OLD_CLOSE)] {
        if s.ends_with(close) { if let Some(i) = s.rfind(open) { return s[..i].to_string(); } }
    }
    s.into()
}
/// Durable decisions supplied explicitly by the coordinator, not inferred by a helper. Originals and sessions remain intact.
pub fn remember(co: &Co, v: &Value) -> crate::err::Res<Obj> {
    if !v.is_object() || v.to_string().len() > 12000 { crate::fail!("Memory must be a JSON object of at most 12 KB; keep decisions, constraints and open questions, not logs"); }
    for k in ["decisions", "constraints", "questions"] {
        if !v.at(k).is_array() || v.arr(k).iter().any(|x| !x.is_string()) { crate::fail!("Memory needs string arrays: decisions, constraints, questions"); }
    }
    change(co, |c| { c.put("memory", json!({ "at": crate::clock::now(), "content": v })); true })
}
/// A compact fresh view for questions about a project; never starts a task or an agent.
pub fn project(repo: &str) -> Value {
    Value::Array(list(ListOpts::default()).iter().filter(|t| t.s("repo") == repo && t.s("stage") != "done").map(crate::task_status::snapshot).collect())
}
