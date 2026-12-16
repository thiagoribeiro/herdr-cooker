//! Decisions a mandate lets a coordinator make (docs/decisions.md): which tasks wait for one (`decision_of`), what each
//! kind lets the coordinator do (`rights_for`, `right_of`: one table), and the housekeeping pass that finds them for
//! every coordinator with a mandate, whether its autopilot is on or not. A decision is data the board hands over: it
//! approves nothing, and every action it leads to goes through the guards a human's command goes through.
use super::co::Co;
use crate::actions::finish_line::can_send_error;
use crate::autopilot::care::need_of;
use crate::autopilot::record::co_of;
use crate::json::*;
use crate::store::mandates;

/// The failures the board itself raises when it could not get an agent going (its start, a workflow step, its first words):
/// a coordinator may send these back with `retry` when `can_send_error` lets it (an agent task, no login). A login, setup or the agent's own failure stays with the human.
const OPERATIONAL: [&str; 3] = ["start", "workflow", "send"];
/// What a task waits for, as (kind, object): `plan` (the plan as written), `delivery` (finished work, after its review,
/// at the commit reviewed) and `blocked` (a question or a failure its agent cannot get past, or an agent the board could not
/// start). The object says which one: a new plan, commit, question or failure is another decision. A task of another
/// machine, an attempt, one held for the human (control files), a failed review or check, a limit or a permission prompt is the human's.
pub fn decision_of(t: &Obj) -> Option<(&'static str, String)> {
    if t.b("archivedAt") || t.b("host") || t.b("attemptOf") { return None; }
    let st = t.s("stage");
    if st == "plan" && crate::actions::plan::approvable(t) && !crate::plan::read_plan(t).is_empty() { return Some(("plan", crate::plan::plan_mark(t))); }
    if st == "approval" && need_of(t, true) == Some("yes") && t.b("reviewedHead") { return Some(("delivery", t.t("reviewedHead"))); }
    let asks = st == "asks" && t.s("kind") == "question";
    let blocked = if st == "failed" { OPERATIONAL.contains(&t.at("failure").s("stage")) && can_send_error(t) && crate::notify::event_of(t) == "failed" }
        else { (asks || st == "reviewneeds" || st == "approval") && !t.b("limitStop") && crate::notify::event_of(t) == "needs you" };
    if blocked {
        let seen = format!("{st}|{}|{}|{}|{}|{}|{}|{}", t.s("kind"), t.i("since"), t.s("msg"), t.at("failure"), t.at("prFailure"), t.at("syncBlocked"), t.i("reviewRound"));
        return Some(("blocked", super::rules_news::hash(&seen)[..16].to_string()));
    }
    None
}
/// Is this decision (a ledger item) still what the task waits for now (`decision_of`)?
pub fn is(cur: &Option<(&'static str, String)>, i: &Value) -> bool { cur.as_ref().is_some_and(|(k, o)| *k == i.s("kind") && o == i.s("object")) }
/// What a decision of this kind may be answered with: the rights a mandate can give for it.
pub fn rights_for(kind: &str) -> &'static [&'static str] {
    match kind { "plan" => &["approve_plan", "correct"], "delivery" => &["approve_delivery", "correct"], "blocked" => &["correct"], _ => &[] }
}
/// The right a command needs on a decision of this kind: `approve` the plan or the delivery, `tell` and `retry` correct.
/// None: that command is no part of it (a blocked task is never approved).
pub fn right_of(cmd: &str, kind: &str) -> Option<&'static str> {
    match (cmd, kind) { ("approve", "plan") => Some("approve_plan"), ("approve", "delivery") => Some("approve_delivery"), ("tell" | "retry", "plan" | "delivery" | "blocked") => Some("correct"), _ => None }
}
/// Does this mandate hold for this coordinator in this herdr session: active, of its key, made in this session.
pub fn holds(m: &Obj, co: &Co) -> bool {
    mandates::active(m) && m.s("co") == co.settings_key() && crate::herdr::cli::same_socket(m.s("socket"), &co.socket) && m.s("session") == crate::herdr::cli::session_name(&co.socket)
}
/// Does this mandate let this coordinator decide for this task with one of `rights`?
pub fn permits(m: &Obj, co: &Co, t: &Obj, rights: &[&str]) -> bool {
    holds(m, co) && mandates::covers(m, t) && rights.iter().any(|r| m.arr("rights").iter().any(|g| g == r))
}
/// Does the mandate a decision was made under (its id and rev, among `ms`) still let this coordinator decide for this task
/// with one of `rights`: the one check that settles a decision and guards its action.
pub fn still_allowed(item: &Value, ms: &[Obj], co: &Co, t: &Obj, rights: &[&str]) -> bool {
    ms.iter().any(|m| m.s("id") == item.at("mandate").s("id") && m.i("rev") == item.at("mandate").i("rev") && permits(m, co, t, rights))
}
/// The housekeeping pass (next to `notify_pass`): for each coordinator named by a mandate of this session, its
/// decisions are brought up to date and the new ones put in its queue (decide_queue.rs). A mandates file that cannot
/// be read delivers nothing, and says so in the hook log and in `mandate list`.
pub fn pass(tasks: &[Obj], socket: &str) {
    let ms = match mandates::load() { Ok(m) => m, Err(e) => { crate::hook::log(&format!("mandates: {}", e.msg)); return; } };
    let mut keys: Vec<String> = ms.iter().filter(|m| crate::herdr::cli::same_socket(m.s("socket"), socket)).map(|m| m.t("co")).collect();
    keys.sort(); keys.dedup();
    for key in keys {
        let co = co_of(socket, &key);
        if let Err(e) = super::decide_queue::apply(&co, tasks, &ms, crate::clock::now()) { crate::hook::log(&format!("decisions of {}: {}", co.name(), e.msg)); }
    }
}
