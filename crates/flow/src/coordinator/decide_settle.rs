//! Where one decision stands, read again each pass from what is true now: the task, its mandate, the receipt of its
//! action (decide_fence.rs) and the coordinator's turn. `pending` and `deferred` wait to be queued; `queued` waits in
//! the queue; `delivered` was typed in a turn; `acted` and `uncertain` follow an action (never repeated); `consumed` is
//! settled by the task moving on; `stale` was replaced or its mandate ended; `failed` could not be delivered or got no
//! decision in `MAX_TRIES` turns (the human has it, visibly, with why). The board never runs an action itself.
use super::decide::{decision_of, holds, is, rights_for};
use super::decide_fence::read;
use crate::autopilot::tick::ANSWER_MS;
use crate::json::*;
use crate::store::mandates;

/// How long a command may run before its receipt `inFlight` is taken for one that was cut off.
pub const ACTING_MS: i64 = 60_000;
pub const MAX_TRIES: i64 = 3;
pub const RETRY_MS: i64 = 60_000;
pub struct Ctx<'a> { pub co: &'a super::co::Co, pub tasks: &'a [Obj], pub ms: &'a [Obj], pub look: Option<(bool, Value)>, pub now: i64 }
/// Not over yet.
pub fn live(state: &str) -> bool { !["consumed", "stale", "failed"].contains(&state) }
pub fn set(i: &mut Value, state: &str, why: &str) { i["state"] = json!(state); i["why"] = json!(why); }
/// One more try: back to waiting, or `failed` when the tries are used.
pub fn again(i: &mut Value, now: i64, why: &str) {
    let n = i.i("tries") + 1;
    i["tries"] = json!(n); i["retryAt"] = json!(now + RETRY_MS);
    if n >= MAX_TRIES { set(i, "failed", &format!("{why} ({n} tries): left to the human")); } else { set(i, "deferred", why); }
}
/// Its mandate still holds the same: not revoked, not changed, covering the task and giving a right for the kind.
fn valid(i: &Value, x: &Ctx, t: &Obj) -> bool {
    x.ms.iter().any(|m| m.s("id") == i.at("mandate").s("id") && m.i("rev") == i.at("mandate").i("rev") && holds(m, x.co) && mandates::covers(m, t) && rights_for(i.s("kind")).iter().any(|r| m.arr("rights").iter().any(|g| g == r)))
}
/// Brings one decision up to date (`c`: the coordinator's state, for its queue).
pub fn settle(i: &mut Value, x: &Ctx, c: &Obj) {
    if !live(i.s("state")) { return; }
    let t = x.tasks.iter().find(|t| t.s("id") == i.s("task"));
    let cur = t.and_then(decision_of);
    let same = is(&cur, i);
    match read(i.s("key")) {
        Err(e) => return set(i, "uncertain", &format!("the receipt of its action cannot be read: {}", e.msg)),
        Ok(Some(f)) => return match f.s("state") {
            "done" if !same => set(i, "consumed", "the action was taken and the task moved on"),
            "done" if x.now - f.i("at") >= ANSWER_MS && !t.is_some_and(crate::runner::runner_alive) => set(i, "uncertain", "the action was taken and the task is as it was: it is not repeated, the human decides"),
            "done" => set(i, "acted", "the action was taken: waiting for the task to change"),
            "inFlight" if x.now - f.i("at") < ACTING_MS => {}
            "inFlight" => set(i, "uncertain", "an action began and its end was never recorded: it may or may not have happened, it is not repeated"),
            _ => set(i, "uncertain", &format!("the action failed in a way that does not say whether it changed anything: {}", f.s("error"))),
        },
        Ok(None) => {}
    }
    let Some(t) = t.filter(|_| same) else {
        return if cur.is_some() { set(i, "stale", "the task has a newer decision now") } else { set(i, "consumed", "the task moved on") };
    };
    if !valid(i, x, t) { return set(i, "stale", "its mandate was revoked or changed"); }
    match i.s("state") {
        "queued" if !c.arr("queue").iter().any(|m| m.s("id") == i.s("msg")) => set(i, "pending", "its message left the queue before it went in"),
        "delivered" => {
            let turn_ended = x.look.as_ref().is_some_and(|(rest, seq)| *rest && !seq.is_null() && seq != i.at("mark").at("seq")) || c.i("startedAt") != i.at("mark").i("run");
            let late = x.now - i.i("deliveredAt") >= ANSWER_MS && x.look.as_ref().is_some_and(|(rest, _)| *rest);
            if turn_ended || late { again(i, x.now, "its turn ended with no action on it"); }
        }
        _ => {}
    }
}
