//! Persistent task results, summarized once by a small helper and reused until their evidence changes. Status stays live.
pub mod prompt;
pub mod evidence;
pub mod attempt;
pub mod live;
pub mod run;
use crate::json::*;
use crate::store::reviews::current_review;

pub const VERSION: i64 = 1;
/// Only delivery evidence belongs in the cache key. Poll times, progress, stage and a PR's checks do not invalidate it; a
/// landing does (`facts`).
pub fn source(t: &Obj) -> Value {
    let review = current_review(t).map(|r| json!({ "head": r.at("head"), "meets": r.at("meets"), "findings": r.at("findings"),
        "text": r.at("text"), "checks": r.at("checks"), "limitations": r.at("limitations"), "artifacts": r.at("artifacts") })).unwrap_or(Value::Null);
    json!({ "version": VERSION, "id": t.at("id"), "title": t.at("title"), "requirements": t.at("description"),
        "delivery": t.at("summary"), "reportFile": t.at("report").at("file"), "reportDocument": evidence::report(t), "head": t.at("prHead"),
        "check": t.at("check"), "checkPassed": t.at("checkPassed"), "checkShort": t.at("checkShort"), "review": review, "board": facts(t) })
}
/// What the board checked itself, which prevails over the agent's words: the check, the review, the pull request and the
/// merge. A PR's checks going green or red are left out, so only a landing makes the summary again (cedae-boleto/1,
/// 2026-12-01: the summary kept the agent's "not sent to GitHub" after its PR was merged).
pub fn facts(t: &Obj) -> Vec<String> {
    let mut out = vec![];
    if t.at("checkPassed").b("head") { out.push(format!("Board check passed on {}: {}", t.at("checkPassed").s("head"), t.at("checkPassed").s("with"))); }
    if let Some(r) = current_review(t) { out.push(format!("Independent review on {}: meets={}, {} open findings", r.s("head"), r.b("meets"), r.arr("findings").len())); }
    if t.b("pr") {
        let state = if crate::shown::words::merged(t) { "merged" } else if t.s("prState") == "closed" { "closed" } else { "open" };
        out.push(format!("Pull request #{} is {state}", t.s("pr").rsplit('/').next().unwrap_or("")));
    } else if t.b("mergedAt") { out.push("Merged into the base branch by the board".into()); }
    if t.b("doneWhy") { out.push(format!("Done: {}", t.s("doneWhy"))); }
    out
}
pub fn key(t: &Obj) -> String {
    let mut hash = sha1_smol::Sha1::from(source(t).to_string());
    hash.update(prompt::SYSTEM.as_bytes());
    hash.update(prompt::prompt(&Value::Null).as_bytes());
    hash.digest().to_string()
}
pub fn cached(t: &Obj) -> Value {
    let d = t.at("digest");
    if d.s("key") == key(t) && d.at("body").is_object() { d.at("body").clone() } else { Value::Null }
}
pub fn ready(t: &Obj) -> bool {
    !t.b("archivedAt") && !t.b("attemptOf") && (t.b("summary") || t.b("report")) &&
        ["approval", "done", "failed", "reviewneeds", "nosummary"].contains(&t.s("stage"))
}
/// Deterministic references are added by the board, never invented by the helper.
pub fn result(t: &Obj, mut body: Value) -> Value {
    body["observed"] = json!(facts(t));
    json!({ "key": key(t), "version": VERSION, "at": crate::clock::now(), "body": body,
        "evidence": evidence::references(t) })
}
pub fn reuse_on() -> bool { crate::store::settings::lookup::setting("summary.reuse", None) == json!(true) }
/// How many earlier summaries are kept for `summary.reuse`.
const PAST: usize = 3;
/// Moves the current `digest` (if it is another one than `new_key`) to `digestPast` by its key, keeping the last `PAST`.
fn archive(t: &mut Obj, new_key: &str) {
    let old = t.remove("digest").unwrap_or_default();
    let past = t.obj_mut("digestPast");
    past.remove(new_key);
    if old.b("key") && old.s("key") != new_key { let k = old.t("key"); past.put(&k, old); }
    while past.len() > PAST {
        let oldest = past.iter().min_by_key(|(_, v)| v.i("at")).map(|(k, _)| k.clone()).unwrap_or_default();
        past.remove(&oldest);
    }
    if past.is_empty() { t.remove("digestPast"); }
}
/// The summary of this body, for the evidence the task has now.
pub fn put(t: &mut Obj, body: Value) {
    let new = result(t, body);
    if reuse_on() { archive(t, new.s("key")); }
    t.put("digest", new);
}
/// With `summary.reuse`: the summary this evidence had before is the current one again, with no helper call.
pub fn reuse(t: &mut Obj) -> bool {
    if !reuse_on() { return false; }
    let k = key(t);
    let Some(mut was) = t.get_mut("digestPast").and_then(|p| p.as_object_mut()).and_then(|p| p.remove(&k)).filter(|d| d.at("body").is_object()) else { return false };
    was["by"] = json!("reuse");
    was["at"] = json!(crate::clock::now()); // it is current from now: the chat orders results by this
    archive(t, &k);
    t.put("digest", was);
    true
}
/// A result can be displayed even if its coordinator is asleep. This never queues a model turn.
pub fn messages(co: &crate::coordinator::co::Co) -> Vec<crate::agents::talk::Said> {
    use crate::store::tasks::{list, ListOpts};
    let mut out = vec![];
    for t in list(ListOpts::default()) {
        let socket = t.at("link").s("socket");
        if (!socket.is_empty() && !crate::herdr::cli::same_socket(socket, &co.socket)) ||
            t.so("coordinator").unwrap_or("main") != co.settings_key() { continue; }
        let body = cached(&t);
        if body.is_null() && !ready(&t) { continue; }
        let delivery = if body.is_null() { if t.b("summary") { t.t("summary") } else { t.at("report").t("link") } } else { prompt::display(&body) };
        if delivery.is_empty() { continue; }
        let at = if body.is_null() { if t.b("workedAt") { t.i("workedAt") } else { t.i("at") } } else { t.at("digest").i("at") };
        out.push(crate::agents::talk::Said { you: false, at,
            text: format!("{} · Task result\n{}\n{}", t.s("id"), delivery,
                crate::task_status::next_step(&t).1) });
    }
    out.sort_by_key(|m| m.at);
    out.drain(..out.len().saturating_sub(12));
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_landing_is_a_board_fact_and_makes_the_summary_again() {
        let before = obj(json!({ "id": "x/1", "stage": "approval", "summary": "Change only on the branch, not sent to GitHub.", "pr": "https://github.com/o/r/pull/2", "prState": "passing" }));
        let mut after = before.clone();
        after.put("stage", "done"); after.put("prMerged", true); after.put("prState", "merged"); after.put("doneWhy", "Already merged in #2");
        let want = json!(["Pull request #2 is merged", "Done: Already merged in #2"]);
        assert_eq!(source(&after)["board"], want);
        assert_eq!(result(&after, json!({}))["body"]["observed"], want);
        assert_eq!(source(&before)["board"], json!(["Pull request #2 is open"]));
        assert_ne!(key(&before), key(&after));
        let mut failing = before.clone();
        failing.put("prState", "failing");
        assert_eq!(key(&before), key(&failing), "a PR's checks do not make the summary again");
    }
}
