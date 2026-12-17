//! The ledger of decisions in a coordinator's state (`decisions: { version, items }`) and their way into its queue:
//! one `Board decision:` message at a time in the queue the human's words use, typed by the same pump, only when the
//! Coordinator is at rest and no message of anyone else waits (a message of the human's takes it out again). A key,
//! `task|kind|object`, is entered once, in any state: the same plan, commit or question is never a second decision.
//! The ledger is read strictly: one that cannot be read delivers nothing and is never started afresh.
use super::co::Co;
use super::decide::{decision_of, holds, permits, rights_for};
use super::decide_settle::{again, live, set, settle, Ctx};
use super::decide_turn::turn_ended;
use super::state::{change, get, pumping, strict};
use crate::err::Res;
use crate::json::*;

pub const WORDS: &str = "Board decision:";
const KEPT: usize = 40;
/// Words that would pass for the board's: marked as none by `wake::escape`.
pub fn is_decision(text: &str) -> bool { text.starts_with(WORDS) }
/// What the chat shows of it: only the first line.
pub fn said(text: &str) -> String { text.lines().next().unwrap_or("").trim().to_string() }
/// Written by the board and not the human's words: a wake (autopilot/wake.rs) or a decision.
pub fn board_words(m: &Value) -> bool { m.b("autopilot") || m.b("decision") }
pub fn items(c: &Obj) -> Vec<Value> { c.at("decisions").arr("items").to_vec() }
fn check(c: &Obj) -> Res<()> {
    let d = c.at("decisions");
    if !d.is_null() && (d.i("version") != 1 || !d.at("items").is_array()) { crate::fail!("its decisions are of a version this board does not read: they were left as they are, nothing is delivered."); }
    Ok(())
}
fn save(c: &mut Obj, mut list: Vec<Value>) {
    let over = list.iter().filter(|i| !live(i.s("state"))).count().saturating_sub(KEPT);
    let mut drop = over;
    list.retain(|i| live(i.s("state")) || { let keep = drop == 0; drop = drop.saturating_sub(1); keep });
    c.put("decisions", json!({ "version": 1, "items": list }));
}
fn tag(id: &str) -> String { crate::store::keys::say_id(id, &crate::store::keys::repo_keys()) }
/// The message: why it woke in a line, and the decisions as data for the coordinator to look up (never a transcript).
fn message(id: &str, list: &[&Value]) -> Value {
    let words = list.iter().map(|i| format!("{} {}", tag(i.s("task")), match i.s("kind") { "plan" => "plan is ready", "delivery" => "delivery is ready", _ => "is blocked" })).collect::<Vec<_>>().join(", ");
    let data = list.iter().map(|i| json!({ "key": i.at("key"), "ref": i.at("ref"), "task": i.at("task"), "kind": i.at("kind"), "object": i.at("object"), "mandate": i.at("mandate"), "rights": i.at("rights"), "read": format!("board details {}", i.s("task")) })).collect::<Vec<_>>();
    let text = format!("{WORDS} {words}\n\n<herdr-cooker-decision>{}</herdr-cooker-decision>", json!({ "version": 1, "decisions": data }));
    json!({ "id": id, "text": text, "said": format!("{WORDS} {words}"), "decision": true, "at": crate::clock::now() })
}
/// Brings the coordinator's decisions up to date and queues what is ready (decide.rs: the pass).
pub fn apply(co: &Co, tasks: &[Obj], ms: &[Obj], now: i64) -> Res<()> {
    let c0 = strict(co)?;
    if let Some(c) = &c0 { check(c)?; }
    let mine: Vec<&Obj> = ms.iter().filter(|m| holds(m, co)).collect();
    // What waits for a decision now, under a mandate that gives a right for it.
    let found: Vec<(&Obj, &'static str, String, &Obj)> = tasks.iter().filter_map(|t| {
        let (kind, object) = decision_of(t)?;
        let m = mine.iter().find(|m| permits(m, co, t, rights_for(kind)))?;
        Some((t, kind, object, *m))
    }).collect();
    let held = c0.as_ref().map(items).unwrap_or_default();
    let turn_open = c0.as_ref().is_some_and(|c| c.at("decision").b("id") && !c.at("decision").b("ended"));
    if found.is_empty() && !turn_open && !held.iter().any(|i| live(i.s("state"))) { return Ok(()); }
    let look = c0.as_ref().and_then(|c| crate::autopilot::tick::seen(co, c));
    let ctx = Ctx { co, tasks, ms, look, now };
    let mut kick = false;
    change(co, |c| {
        let seen = |c: &Obj| (c.at("decisions").clone(), c.at("queue").clone(), c.at("decision").clone());
        let before = seen(c);
        let mut list = items(c);
        // A start that failed took nothing in: what waited in it goes back to waiting, a few times and then no more.
        let queued = c.arr("queue").iter().all(|m| m.b("decision")) && !c.arr("queue").is_empty();
        if queued && c.b("error") && !pumping(c) {
            let why = format!("the Coordinator could not take it: {}", c.s("error"));
            for i in list.iter_mut().filter(|i| i.s("state") == "queued") { again(i, now, &why); }
        }
        // It would wait at a permission prompt (coordinator.access ask): what was queued is taken back, and says why (hold).
        if crate::autopilot::record::words(co, "coordinator.access") == "ask" { for i in list.iter_mut().filter(|i| i.s("state") == "queued") { set(i, "pending", ""); } }
        for i in list.iter_mut() { settle(i, &ctx, c); }
        // The turn of the last decision ended: whatever is typed next in the terminal is the human's (decide_turn.rs).
        if c.at("decision").b("id") && !c.at("decision").b("ended") && turn_ended(c.at("decision").at("mark"), c, &ctx.look) { c.obj_mut("decision").put("ended", true); }
        for (t, kind, object, m) in &found {
            let key = format!("{}|{kind}|{object}", t.s("id"));
            if list.iter().any(|i| i.s("key") == key) { continue; }
            let rights: Vec<&str> = rights_for(kind).iter().copied().filter(|r| m.arr("rights").iter().any(|g| g == r)).collect();
            list.push(json!({ "key": key, "ref": super::rules_news::hash(&key)[..8], "task": t.s("id"), "kind": kind, "object": object, "mandate": { "id": m.s("id"), "rev": m.i("rev") }, "rights": rights, "state": "pending", "tries": 0, "at": now }));
        }
        // What is in the queue is what its items say: a message nobody waits for any more is taken out.
        let wanted: Vec<String> = list.iter().filter(|i| i.s("state") == "queued").map(|i| i.t("msg")).collect();
        let mut queue: Vec<Value> = c.arr("queue").iter().filter(|m| !m.b("decision") || wanted.contains(&m.t("id"))).cloned().collect();
        let ready = |i: &Value| ["pending", "deferred"].contains(&i.s("state")) && i.i("retryAt") <= now;
        if list.iter().any(ready) {
            let hold = hold(c, co, &queue, &ctx.look);
            if let Some(why) = hold { for i in list.iter_mut().filter(|i| ready(i) && i.s("why") != why) { i["why"] = json!(why); } }
            else {
                let id = queue.iter().find(|m| m.b("decision")).map(|m| m.t("id")).unwrap_or_else(crate::util::uuid);
                for i in list.iter_mut().filter(|i| ready(i)) { set(i, "queued", ""); i["msg"] = json!(id); }
                let all: Vec<&Value> = list.iter().filter(|i| i.s("state") == "queued" && i.s("msg") == id).collect();
                let m = message(&id, &all);
                match queue.iter_mut().find(|q| q.s("id") == id) { Some(q) => { q["text"] = m["text"].clone(); q["said"] = m["said"].clone(); } None => queue.push(m) }
                c.put("error", ""); c.put("stopped", false);
                kick = true;
            }
        }
        c.put("queue", queue);
        save(c, list);
        seen(c) != before
    })?;
    if kick { super::requests::kick(co); }
    Ok(())
}
/// Why a decision cannot go in now (None: it can). The words are kept on the item, so the human can read them.
fn hold(c: &Obj, co: &Co, queue: &[Value], look: &Option<(bool, Value)>) -> Option<String> {
    if super::requests::herdr_up(&co.socket).is_err() { return Some("herdr is not running".into()); }
    if let Err(e) = super::requests::known(co) { return Some(e.msg); }
    if !c.b("run") && super::who::choice_of(co).is_none() { return Some(super::who::OFF_WORDS.into()); }
    if crate::autopilot::record::words(co, "coordinator.access") == "ask" { return Some("the Coordinator asks before it acts (coordinator.access ask): it would wait at a permission prompt".into()); }
    if queue.iter().any(|m| !m.b("decision")) { return Some("waits behind a message in the Coordinator's queue".into()); }
    if c.b("typed") || look.as_ref().is_some_and(|(rest, _)| !rest) { return Some("the Coordinator is in a turn: it hears this when it is at rest".into()); }
    None
}
/// A message of the human's went into the queue (`c` as `send` writes it): a decision not typed yet waits behind it.
pub fn yield_to_you(c: &mut Obj) {
    let mut list = items(c);
    let waiting = list.iter().any(|i| i.s("state") == "queued");
    if !waiting { return; }
    for i in list.iter_mut().filter(|i| i.s("state") == "queued") { set(i, "pending", "gave way to a message of the human's"); }
    let queue: Vec<Value> = c.arr("queue").iter().filter(|m| !m.b("decision")).cloned().collect();
    c.put("queue", queue);
    save(c, list);
}
/// The pump typed a decision in (`c` as it writes it): its decisions are delivered, and this turn is theirs. `started`:
/// this pump started the coordinator for it, so its new run counts as at rest.
pub fn typed(c: &mut Obj, m: &Value, started: bool) {
    let at = c.i("sentAt");
    if started { if let Some(mk) = c.get_mut("mark").and_then(|x| x.as_object_mut()) { mk.put("rest", true); } }
    let mark = c.at("mark").clone();
    let mut list = items(c);
    let mut keys = vec![];
    for i in list.iter_mut().filter(|i| i.s("msg") == m.s("id") && i.s("state") == "queued") { set(i, "delivered", ""); i["deliveredAt"] = json!(at); i["mark"] = mark.clone(); keys.push(i["key"].clone()); }
    save(c, list);
    c.put("decision", json!({ "id": m.at("id"), "keys": keys, "at": at, "mark": mark }));
}
/// The human settles a decision whose outcome was unknown (`mandate resolve <ref>`): `retry` clears its receipt and
/// lets it be decided again; else it is closed. Returns what was done.
pub fn resolve(co: &Co, reference: &str, retry: bool) -> Res<String> {
    let mut said = String::new();
    change(co, |c| {
        let mut list = items(c);
        let Some(i) = list.iter_mut().find(|i| i.s("ref") == reference && live(i.s("state"))) else { return false };
        if retry { let _ = super::decide_fence::clear(i.s("key")); i["tries"] = json!(0); i["retryAt"] = json!(0); set(i, "pending", "reopened by the human"); said = format!("{}: decided again", i.s("task")); }
        else { set(i, "consumed", "closed by the human"); said = format!("{}: closed", i.s("task")); }
        save(c, list);
        true
    })?;
    if said.is_empty() { crate::fail!("No open decision {reference} on {}.", co.name()); }
    if retry { super::requests::kick(co); }
    Ok(said)
}
/// Its decisions, for `mandate list`.
pub fn of(co: &Co) -> Vec<Value> { get(co).map(|c| items(&c)).unwrap_or_default() }
