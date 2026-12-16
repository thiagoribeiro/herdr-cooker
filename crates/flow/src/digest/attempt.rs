//! One summary call, whichever summary it makes (a delivery's, digest/run.rs; a live one, digest/live.rs): its claim
//! under the one lease of the machine (one call at a time, across processes), its mark on the task (`field`: when, its
//! tries, why it failed), and the call itself with its tokens counted (`usage`) and the lease given back.
use crate::agents::adapter::{one_shot, OneShot};
use crate::json::*;
use crate::store::files::{data_dir, marker, marker_alive, read_json, with_lock_wait, write_json};
use crate::store::tasks::{update, Change};
use crate::store::settings::values::AgentName as Agent;
pub type Done = Box<dyn FnOnce(i32, String, String) + Send>;
pub type Run<'a> = &'a dyn Fn(OneShot, &[(&str, &str)], Done);
const LEASE_MS: i64 = 60000;
fn lease() -> std::path::PathBuf { data_dir().join("summary-call.json") }

/// The summary helper, when one can run: `summary.agent` (as an attempt records it) and its program, unless it is
/// `none`, refused on this machine, or a program with no one-shot mode for summaries (only claude and pi have one).
pub fn helper() -> Option<(String, Agent)> {
    let agent = crate::store::settings::lookup::setting_text("summary.agent", None);
    if agent == "none" { return None; }
    let who = crate::store::settings::values::agent_of(&agent);
    (crate::agents::models::allow::start_refusal(&who.kind).is_none() && ["claude", "pi"].contains(&who.kind.as_str())).then_some((agent, who))
}

/// Claims the call for task `id`, unless another call holds the lease (Err: the lease is busy). `pick` reads the task
/// under its lock and says the attempt's mark (with its `key`), or None when nothing is due; the mark is written to
/// `field` with the time of the claim, `at` (`now`). The task as it was claimed.
pub fn claim(id: &str, field: &str, now: i64, pick: impl FnOnce(&Obj) -> Option<Obj>) -> Result<Option<Obj>, ()> {
    let mut claimed = None;
    let locked = with_lock_wait("summary-call", 0, || {
        let old = read_json(&lease()).unwrap_or(Value::Null);
        if now - old.i("at") < LEASE_MS && marker_alive(&old) { return Ok(()); }
        let _ = update(id, |t| {
            let Some(m) = pick(t) else { return Ok(Change::Keep) };
            let mut mark = marker(); mark.put("at", now);
            for (k, v) in m { mark.insert(k, v); }
            t.put(field, mark.clone());
            claimed = Some(t.clone());
            write_json(&lease(), &Value::Object(mark))?;
            Ok(Change::Write)
        });
        Ok(())
    });
    if locked.is_err() { return Err(()); }
    Ok(claimed)
}
/// Gives the lease back, when it is still this claim's.
pub fn release(key: &str, began: i64) {
    let _ = with_lock_wait("summary-call", 0, || {
        let v = read_json(&lease()).unwrap_or(Value::Null);
        if v.s("key") == key && v.i("at") == began { let _ = std::fs::remove_file(lease()); }
        Ok(())
    });
}
/// Changes the attempt claimed at `began`, unless a newer one took its place.
pub fn mark(id: &str, field: &str, began: i64, f: impl FnOnce(&mut Obj)) {
    let _ = update(id, |t| { if t.at(field).i("at") != began { return Ok(Change::Keep); } f(t.obj_mut(field)); Ok(Change::Write) });
}
/// The call for the claimed attempt (`field`, at `began`, with `key`): the helper `who` asked `text`, its tokens added
/// to `usage`, and `done` handed its exit code and its result's text. The lease is given back after `done`. A helper
/// the budget refuses is no try: its count goes back and its reason is the attempt's error.
#[allow(clippy::too_many_arguments)]
pub fn call(task: &Obj, field: &'static str, usage: &'static str, key: &str, began: i64, who: &Agent, text: &str, system: &str, run: Run, done: impl FnOnce(i32, &str) + Send + 'static) {
    let id = task.t("id");
    let lean = !task.at(field).b("plain");
    let Some(mut cmd) = one_shot(&who.kind, &who.model, "", text, system, lean) else {
        mark(&id, field, began, |a| { a.put("error", "Summary program has no one-shot mode"); a.put("finishedAt", crate::clock::now()); });
        return release(key, began);
    };
    if who.kind == "claude" { cmd.args.extend(["--output-format".into(), "json".into()]); }
    let claim = match crate::budget::helpers::begin(&format!("summary:{id}"), task.s("repo"), &who.kind) {
        Ok(c) => c,
        Err(e) => { mark(&id, field, began, |a| { a.put("attempts", (a.i("attempts") - 1).max(0)); a.put("error", e.msg.clone()); }); return release(key, began); }
    };
    crate::journal::context::sent("summarizer", Some(task), if field == "liveAttempt" { "live" } else { "digest" }, text);
    let key = key.to_string();
    run(cmd, &[], Box::new(move |code, out, err| {
        let _ = crate::budget::helpers::finish(claim, &out); // keep the original envelope for the usage below
        if code != 0 && lean && crate::re!(r"(?i)unknown (option|argument)|unrecognized|unexpected argument").is_match(&err) { mark(&id, field, began, |a| a.put("plain", true)); }
        let envelope = serde_json::from_str::<Value>(&out).ok();
        let raw = envelope.as_ref().filter(|v| v.at("result").is_string() && v.at("usage").is_object());
        let _ = update(&id, |t| {
            let total = t.obj_mut(usage);
            total.put("calls", total.i("calls") + 1);
            if let Some(v) = raw { for k in ["input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens", "output_tokens"] { total.put(k, total.f(k) + v.at("usage").f(k)); } }
            else { total.put("unmeasuredCalls", total.i("unmeasuredCalls") + 1); }
            Ok(Change::Write)
        });
        if let Some(v) = raw { mark(&id, field, began, |a| { a.put("usage", v.at("usage").clone()); a.put("durationMs", (crate::clock::now() - began).max(0)); }); }
        done(code, raw.map(|v| v.s("result")).unwrap_or(&out));
        release(&key, began);
    }));
}
