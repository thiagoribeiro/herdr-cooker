//! The fence of a decision's one action (docs/decisions.md). A decision turn may run `approve`, `tell` or `retry` once
//! for each decision: before the command runs (also each item of a `batch`: they all go through `cli::tasks::command`)
//! `begin` checks the mandate and the task as they stand now and writes, durably, a receipt `inFlight` for the
//! decision; `end` says what became of it. A decision that has a receipt, in any state, refuses every later action: a
//! turn typed twice, a crash after the command was accepted, a `tell` that queued its words while the task still shows
//! the same stage. What is not known stays `uncertain` until the human settles it (`mandate resolve`).
use super::decide::{decision_of, holds, is, right_of};
use super::decide_turn::decision_turn;
use crate::autopilot::allow::approve_barred;
use crate::err::{Error, Kind, Res};
use crate::json::*;
use crate::store::files::{data_dir, load_obj, with_lock_wait, write_json_durable};
use crate::store::{mandates, tasks::find};
use std::path::PathBuf;

pub struct Fence { file: PathBuf, lock: String }
fn name(key: &str) -> String { super::rules_news::hash(key) }
fn file_of(key: &str) -> PathBuf { data_dir().join("decisions").join(format!("{}.json", name(key))) }
/// A decision's receipt: None when no action was ever begun for it; an error when it cannot be read.
pub fn read(key: &str) -> Res<Option<Obj>> { load_obj(&file_of(key)) }
/// The human's `mandate resolve --retry`: the receipt goes, the decision may be made again.
pub fn clear(key: &str) -> Res<()> { with_lock_wait(&format!("decision:{}", name(key)), 5000, || { let _ = std::fs::remove_file(file_of(key)); Ok(()) }) }
fn already(o: &Obj) -> String { format!("Refused in a decision turn: this decision was already acted on ({}, {} {}). It is not repeated: the human settles what is unknown (herdr-cooker mandate resolve).", o.s("state"), o.s("cmd"), o.s("task")) }
fn no<T>(msg: String) -> Res<T> { Err(Error::refused(msg)) }
/// Before an action: None when the caller is not in a decision turn or the command is no action. Else the decision of
/// this turn that covers the task as it stands now is found and its mandate checked (revoked, changed, or without the
/// right: refused), and the receipt written. `--anyway`, another machine's task and a blocked task's approval are refused.
pub fn begin(cmd: &str, pos: &[String], flags: &Obj) -> Res<Option<Fence>> {
    if !["approve", "tell", "retry"].contains(&cmd) { return Ok(None); }
    let Some(co) = crate::autopilot::turn::caller() else { return Ok(None) };
    let Some(turn) = decision_turn(&co) else { return Ok(None) };
    if cmd == "tell" && pos.get(2).is_none() { return no("Refused in a decision turn: tell needs the words to send.".into()); }
    if flags.b("anyway") { return no("Refused in a decision turn: approve --anyway. The gate's override is the human's only.".into()); }
    let t = find(pos.get(1).map(String::as_str).unwrap_or(""))?;
    if t.b("host") { return no(format!("Refused in a decision turn: {} is on another machine.", t.s("id"))); }
    let now = decision_of(&t);
    let ledger = super::state::get(&co).map(|c| super::decide_queue::items(&c)).unwrap_or_default();
    let ours = |i: &&Value| i.s("task") == t.s("id") && turn.arr("keys").iter().any(|k| k == i.at("key"));
    let Some(item) = ledger.iter().filter(ours).find(|i| is(&now, i)).or_else(|| ledger.iter().find(ours)) else {
        return no(format!("Refused in a decision turn: {} is not one of this turn's decisions.", t.s("id")));
    };
    if let Some(o) = read(item.s("key"))? { return no(already(&o)); }
    if !is(&now, item) { return no(format!("Refused in a decision turn: {} is no longer as this decision saw it (the plan, commit or question changed).", t.s("id"))); }
    let Some(right) = right_of(cmd, item.s("kind")) else { return no(format!("Refused in a decision turn: a {} decision never allows {cmd}.", item.s("kind"))) };
    let ok = mandates::load()?.iter().any(|m| m.s("id") == item.at("mandate").s("id") && m.i("rev") == item.at("mandate").i("rev") && holds(m, &co) && mandates::covers(m, &t) && m.arr("rights").iter().any(|r| r == right));
    if !ok {
        return no(format!("Refused in a decision turn: mandate {} was revoked or changed, or does not give {right} for {}.", item.at("mandate").s("id"), t.s("id")));
    }
    if cmd == "approve" { if let Some(why) = approve_barred(&t) { return no(format!("Refused in a decision turn: approve {}. {why}", t.s("id"))); } }
    let (key, lock) = (item.t("key"), format!("decision:{}", name(item.s("key"))));
    let file = file_of(&key);
    let sig = name(&format!("{cmd}|{}|{}", t.s("id"), pos.iter().skip(2).cloned().collect::<Vec<_>>().join(" ")));
    with_lock_wait(&lock, 5000, || {
        let old = load_obj(&file).or_else(|e| no(format!("Refused in a decision turn: the receipt of this decision cannot be read ({}). Nothing is repeated until the human settles it: herdr-cooker mandate resolve.", e.msg)))?;
        if let Some(o) = old { return no(already(&o)); }
        write_json_durable(&file, &json!({ "version": 1, "key": key, "state": "inFlight", "cmd": cmd, "task": t.s("id"), "sig": sig, "object": item.at("object"), "mandate": item.at("mandate"), "co": co.key(), "at": crate::clock::now() }))
    })?;
    Ok(Some(Fence { file, lock }))
}
/// After it: `done`; a refusal made before anything ran leaves no receipt (the decision may be acted on); any other
/// failure is not known to have changed nothing: `uncertain`.
pub fn end<T>(f: Option<Fence>, r: &Res<T>) {
    let Some(f) = f else { return };
    let _ = with_lock_wait(&f.lock, 5000, || {
        let Ok(Some(mut o)) = load_obj(&f.file) else { return Ok(()) };
        match r {
            Err(e) if e.kind == Kind::Refused => { let _ = std::fs::remove_file(&f.file); return Ok(()); }
            Ok(_) => o.put("state", "done"),
            Err(e) => { o.put("state", "uncertain"); o.put("error", e.msg.clone()); }
        }
        o.put("endedAt", crate::clock::now());
        write_json_durable(&f.file, &Value::Object(o))
    });
}
