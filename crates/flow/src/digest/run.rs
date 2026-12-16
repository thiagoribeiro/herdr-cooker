//! Detached, globally bounded summary calls with cross-process claims, retry backoff and rejection of late results.
use super::*;
use super::attempt::{call, claim, mark, release};
pub use super::attempt::{Done, Run};
use crate::store::{files::{marker_alive, with_lock_wait}, settings::lookup::setting_text, settings::values::agent_of, tasks::{update, Change}};

pub fn tick(tasks: &[Obj]) {
    // Commands and task runners exit after housekeeping. The summary must own a detached runner, not their thread.
    if crate::runner::inline() || setting_text("summary.agent", None) == "none" { return; }
    let now = crate::clock::now();
    let agent = setting_text("summary.agent", None);
    let delivery_due = |t: &Obj| ready(t) && cached(t).is_null() &&
        (t.at("digestAttempt").s("key") != key(t) || t.at("digestAttempt").s("agent") != agent || (t.at("digestAttempt").i("attempts") < 3 && now >= t.at("digestAttempt").i("retryAt")));
    if !tasks.iter().any(|t| delivery_due(t) || super::live::due(t, now)) { return; }
    let _ = with_lock_wait("summary-job", 0, || {
        let path = crate::store::files::data_dir().join("summary-job.json");
        let old = crate::store::files::read_json(&path).unwrap_or(Value::Null);
        if marker_alive(&old) && now >= old.i("at") && now - old.i("at") < 120000 { return Ok(()); }
        let pid = crate::housekeeping::spawn_loose(&["run", "summaries", "-"]);
        if pid > 0 { crate::store::files::write_json(&path, &json!({ "pid": pid, "start": crate::store::files::proc_start(pid as i64), "at": now }))?; }
        Ok(())
    });
}
/// Keep the dedicated process alive until its helper delivers or times out. No UI/keeper thread is blocked.
pub fn job() {
    let tasks = crate::store::tasks::list(Default::default());
    let (tx, rx) = std::sync::mpsc::channel();
    let launched = std::cell::Cell::new(false);
    let run = |cmd, env: &[(&str, &str)], done: Done| {
        launched.set(true);
        let tx = tx.clone();
        crate::watcher::run_helper(cmd, env, move |code, out, err| { done(code, out, err); let _ = tx.send(()); });
    };
    tick_with(&tasks, &run);
    if !launched.get() { super::live::tick_with(&tasks, &run); } // the delivery's summaries first: one call at a time
    if launched.get() { let _ = rx.recv_timeout(std::time::Duration::from_secs(55)); }
}
pub fn tick_with(tasks: &[Obj], run: Run) {
    let agent = setting_text("summary.agent", None);
    if agent == "none" { return; }
    let who = agent_of(&agent);
    if crate::agents::models::allow::start_refusal(&who.kind).is_some() { return; }
    if !["claude", "pi"].contains(&who.kind.as_str()) { return; }
    let now = crate::clock::now();
    for seen in tasks {
        if !ready(seen) || !cached(seen).is_null() { continue; }
        let id = seen.t("id");
        // One summary at a time, including when several board/keeper processes tick together.
        let Ok(claimed) = claim(&id, "digestAttempt", now, |t| {
            if !ready(t) || !cached(t).is_null() { return None; }
            let key = key(t);
            let same = t.at("digestAttempt").s("key") == key && t.at("digestAttempt").s("agent") == agent;
            let attempts = if same { t.at("digestAttempt").i("attempts") } else { 0 };
            if attempts >= 3 || (t.at("digestAttempt").s("key") == key && now < t.at("digestAttempt").i("retryAt")) { return None; }
            Some(obj(json!({ "key": key, "plain": same && t.at("digestAttempt").b("plain"), "agent": agent, "retryAt": now + 300000, "attempts": attempts + 1 })))
        }) else { return };
        let Some(task) = claimed else { continue };
        let expected = task.at("digestAttempt").t("key");
        // Evidence summarised before (`summary.reuse`) needs no model either.
        let mut reused = false;
        let _ = update(&id, |t| { reused = key(t) == expected && reuse(t); Ok(if reused { Change::Write } else { Change::Keep }) });
        if reused { release(&expected, now); continue; }
        // An already structured delivery needs no model to reword it.
        if let Some(body) = prompt::parse(task.s("summary")).filter(|_| !task.b("review")) {
            let _ = update(&id, |t| { if key(t) != expected { return Ok(Change::Keep); } put(t, body); t.obj_mut("digest").put("by", "agent"); Ok(Change::Write) });
            release(&expected, now); continue;
        }
        let input = source(&task);
        // Never silently truncate requirements or evidence. Oversized evidence remains available in full.
        if input.to_string().len() > 64000 {
            failed(&id, &expected, "Evidence exceeds 64 KB; inspect the original delivery", now);
            release(&expected, now); continue;
        }
        let key0 = expected.clone();
        call(&task, "digestAttempt", "digestUsage", &expected, now, &who, &prompt::prompt(&input), prompt::SYSTEM, run, move |code, out| {
            let body = (code == 0).then(|| prompt::parse(out)).flatten();
            if let Some(body) = body {
                let _ = update(&id, |t| {
                    if key(t) != key0 || t.at("digestAttempt").i("at") != now || !ready(t) { return Ok(Change::Keep); }
                    put(t, body);
                    t.obj_mut("digestAttempt").put("finishedAt", crate::clock::now());
                    Ok(Change::Write)
                });
            } else { failed(&id, &key0, "Summary unavailable; original evidence retained", now); }
        });
        return;
    }
}
fn failed(id: &str, key: &str, reason: &str, began: i64) {
    mark(id, "digestAttempt", began, |a| { if a.s("key") == key { a.put("error", reason); a.put("finishedAt", crate::clock::now()); } });
}
