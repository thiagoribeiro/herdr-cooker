//! Turns you typed straight into the agent's own box: read from its conversation and noted once (store/said_by.rs), so
//! that the brief of a next agent carries your words and the journal says a person stepped in (`human.intervened`:
//! who and when, never the words). Read once a turn: when it ends, and before the program is replaced (a hand-over, a
//! restart that cannot resume), which is when its conversation stops being the task's.
use super::talk::sent_by;
use crate::agents::talk::can_read_talk;
use crate::json::*;
use crate::status_words::who::YOU;
use crate::store::said_by::{imported, note_typed, sum};
use crate::store::tasks::{update, Change, Task};
use std::sync::atomic::{AtomicUsize, Ordering};

/// How many of the newest entries of the conversation are looked at.
const KEEP: usize = 300;
static READS: AtomicUsize = AtomicUsize::new(0);
/// How many times a conversation was read here, in this process (for the tests: once a turn).
pub fn reads() -> usize { READS.load(Ordering::Relaxed) }
/// The typed turns of the agent's conversation that are not noted yet, noted now: when the conversation has each,
/// oldest first. Never the reviewer's conversation.
pub fn take(t: &Obj) -> Vec<i64> {
    let kind = t.t("agent");
    if !can_read_talk(&kind) || !(t.b("session") || t.b("transcript")) { return vec![]; }
    READS.fetch_add(1, Ordering::Relaxed);
    let (id, seen) = (t.s("id"), imported(t.s("id")));
    let mut out = vec![];
    for m in sent_by(t, "agent", &kind, KEEP) {
        if !m.said.you || m.noted || m.by != YOU || m.said.at <= 0 || seen.contains(&(m.said.at, sum(&m.said.text))) { continue; }
        note_typed(id, &m.said.text, m.said.at);
        out.push(m.said.at);
    }
    out
}
/// `take`, then the record of it in the task (`typedIn`: how many in all, the last batch, the turn it was read for),
/// which the journal reads its events from. `turn`: the turn read for, `handled.msg` once it is handled; a turn already
/// read is not read again. The task as it is after, when it changed.
pub fn capture(t: &Task, turn: &Value) -> Option<Task> {
    if t.at("typedIn").at("turn") == turn && !t.b("turnOpen") { return None; }
    let batch: Vec<Value> = take(t).into_iter().map(|at| json!({ "by": YOU, "at": at })).collect();
    update(t.s("id"), |x| {
        let n = x.at("typedIn").i("n") + batch.len() as i64;
        x.put("typedIn", json!({ "n": n, "batch": batch, "turn": turn }));
        Ok(Change::Write)
    }).ok()
}
