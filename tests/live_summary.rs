//! A task's live summary (digest/live.rs): made again only after a significant event, at most once per `summary.live`,
//! from the summary before it and exactly what is new since (each source by its own cursor, never by the count that
//! says one is due), within its input's room; a failure keeps the summary before it as stale, waiting twice as long
//! each time; off with `none`. Its tokens are `summarizer/live`.
use crate::common;
use common::*;
use serde_json::{json, Value};
use std::cell::RefCell;
use sw::json::*;
use sw::store::tasks::patch;

const T0: i64 = 2_000_000_000_000;
const MIN: i64 = 60_000;
/// A task under way, with an agent.
fn under_way(settings: Value) -> (World, String) {
    let w = world_with(Opts { settings, ..Default::default() });
    let id = w.add("Format v2");
    sw::clock::set(Some(T0));
    patch(&id, |t| { t.put("stage", "working"); t.put("agent", "claude"); t.obj_mut("link").put("pane", "w1:p1"); }).unwrap();
    (w, id)
}
fn on() -> Value { json!({ "summary.agent": "claude/haiku" }) }
/// One tick, the helper answering `answer` (or failing with `code`); the prompts asked so far are kept.
fn tick(id: &str, asked: &RefCell<Vec<String>>, code: i32, answer: &str) {
    sw::digest::live::tick_with(&[task(id)], &|cmd, _, done| {
        asked.borrow_mut().push(cmd.stdin.clone().unwrap_or_else(|| cmd.args.join(" ")));
        done(code, json!({ "type": "result", "result": answer, "usage": { "input_tokens": 300, "output_tokens": 40 } }).to_string(), String::new());
    });
}
fn says(text: &str) -> String { json!({ "summary": text }).to_string() }
fn summary(id: &str) -> String { task(id).at("liveSummary").at("body").t("summary") }
/// A turn ends a second later.
fn ends_turn(id: &str, said: &str) { sw::clock::advance(1000); patch(id, |t| { t.put("handled", json!({ "at": sw::clock::now(), "msg": format!("m{}", sw::clock::now()) })); t.put("said", said); }).unwrap(); }

#[test]
fn each_call_is_given_exactly_what_is_new_since_the_last_by_each_sources_own_cursor() {
    let (_w, id) = under_way(on());
    let asked = RefCell::new(vec![]);
    patch(&id, |t| t.put("steps", json!([{ "at": T0, "msg": "step A: tests 3 passed" }]))).unwrap();
    ends_turn(&id, "Wrote A.");
    tick(&id, &asked, 0, &says("A is done."));
    assert_eq!(summary(&id), "A is done.");
    assert!(asked.borrow()[0].contains("step A") && asked.borrow()[0].contains("Wrote A."));
    // With the clock standing still: two more steps at the same time, your words typed earlier than them, a review.
    patch(&id, |t| { let mut s = t.arr("steps").to_vec(); s.push(json!({ "at": T0, "msg": "step B" })); s.push(json!({ "at": T0, "msg": "step C" })); t.put("steps", s); }).unwrap();
    sw::store::said_by::note_typed(&id, "step D: keep the old name", T0 - 10 * MIN);
    patch(&id, |t| t.put("reviews", json!([{ "round": 1, "meets": false, "text": "review E: a test is missing", "findings": [{ "severity": "major" }] }]))).unwrap();
    tick(&id, &asked, 0, &says("too soon"));
    assert_eq!(asked.borrow().len(), 1, "at most once per summary.live");
    sw::clock::advance(5 * MIN);
    tick(&id, &asked, 0, &says("B, C, D and E."));
    let second = asked.borrow()[1].clone();
    for w in ["step B", "step C", "step D", "review E"] { assert_eq!(second.matches(w).count(), 1, "{w} once: {second}"); }
    assert!(!second.contains("step A") && !second.contains("Wrote A.") && second.contains("A is done."), "the summary before, not what it covered: {second}");
    // The count that says a summary is due is no cursor: a jump in it selects nothing again, and no call is made.
    sw::clock::advance(5 * MIN);
    let made = task(&id).at("liveSummary").i("at");
    patch(&id, |t| t.put("liveRev", json!({ "n": 7 }))).unwrap();
    tick(&id, &asked, 0, &says("unused"));
    assert_eq!((asked.borrow().len(), summary(&id), task(&id).at("liveSummary").i("rev")), (2, "B, C, D and E.".into(), 7));
    assert_eq!(task(&id).at("liveSummary").i("at"), made, "words not made again keep their age");
    // A stage of its own is news: it waits for you now.
    sw::clock::advance(5 * MIN);
    patch(&id, |t| { t.put("stage", "approval"); t.put("liveRev", json!({ "n": 8 })); }).unwrap();
    tick(&id, &asked, 0, &says("Waits for your yes."));
    assert!(asked.borrow().len() == 3 && asked.borrow()[2].contains("Stage now: approval"));
    // A said-by file shorter than the cursor (a torn line dropped) is read on from its end.
    patch(&id, |t| { t.obj_mut("liveSummary").obj_mut("from").put("said", 1_000_000); }).unwrap();
    let (news, next) = sw::digest::live::news(&task(&id), task(&id).at("liveSummary").at("from"));
    assert!(!news.iter().any(|n| n.contains("step D")));
    assert_eq!(next.i("said") as u64, std::fs::metadata(sw::store::files::dir_of(&id).join("said-by.jsonl")).unwrap().len());
    // A long backlog, as on a first summary of a task that talked a lot: only its newest bytes are read, within the room.
    for n in 0..100 { sw::store::said_by::note_typed(&id, &format!("{n}: {}", "y".repeat(1400)), T0 + n); }
    let all = sw::store::said_by::since(&id, 0, u64::MAX).0.len();
    let (newest, _) = sw::store::said_by::since(&id, 0, 48_000);
    assert!(all > 100 && newest.len() < 40 && newest.last().unwrap().s("text").starts_with("99: "), "{all} {}", newest.len());
    let (news, _) = sw::digest::live::news(&task(&id), &Value::Null);
    assert!(news.iter().map(|n| n.len()).sum::<usize>() <= 12_000 && news.iter().any(|n| n.contains("99: ")));
}

#[test]
fn only_significant_events_make_it_again_at_most_twelve_an_hour_and_it_costs_the_summarizers_live_tokens() {
    let (_w, id) = under_way(on());
    let asked = RefCell::new(vec![]);
    ends_turn(&id, "First.");
    tick(&id, &asked, 0, &says("First."));
    // An hour of tokens, a state's flaps and the summary's own writes: no call.
    for m in 0..60 {
        sw::clock::advance(MIN);
        patch(&id, |t| { t.put("spent", json!({ "byRole": { "worker": { "input": m * 10, "requests": m } } })); t.put("msg", format!("flap {m}")); t.put("turnOpen", m % 2 == 0); }).unwrap();
        tick(&id, &asked, 0, &says("unused"));
    }
    assert_eq!(asked.borrow().len(), 1);
    // An hour with a significant event every minute (a turn's end, a check, a review, a turn you typed): 12 calls.
    for m in 0..60 {
        sw::clock::advance(MIN);
        match m % 4 {
            0 => ends_turn(&id, &format!("Turn {m}.")),
            1 => { patch(&id, |t| t.put("stage", "checking")).unwrap(); patch(&id, |t| t.put("stage", "working")).unwrap(); }
            2 => patch(&id, |t| { let mut r = t.arr("reviews").to_vec(); r.push(json!({ "round": m, "meets": true })); t.put("reviews", r); }).map(|_| ()).unwrap(),
            _ => patch(&id, |t| { let n = t.at("typedIn").i("n") + 1; t.put("typedIn", json!({ "n": n, "batch": [{ "by": "you", "at": sw::clock::now() }] })); }).map(|_| ()).unwrap(),
        }
        tick(&id, &asked, 0, &says(&format!("Summary {m}.")));
    }
    assert_eq!(asked.borrow().len(), 1 + 12);
    let m = sw::journal::metrics::report(0, "", &id);
    assert_eq!((m.at("roles").at("summarizer/live").i("input"), m.at("roles").at("summarizer/live").i("requests")), (13 * 300, 13), "{}", m.at("roles"));
}

#[test]
fn a_failure_keeps_the_summary_before_it_as_stale_and_waits_twice_as_long_each_time() {
    let (w, id) = under_way(on());
    let asked = RefCell::new(vec![]);
    ends_turn(&id, "First.");
    tick(&id, &asked, 0, &says("First summary."));
    // The helper fails, then answers nothing that can be read: the summary stays, stale, with why.
    let mut at = vec![];
    for (n, (code, answer)) in [(1, "boom"), (0, "not json"), (1, "boom")].into_iter().enumerate() {
        ends_turn(&id, &format!("Turn {n}."));
        let before = asked.borrow().len();
        for _ in 0..60 { sw::clock::advance(MIN); tick(&id, &asked, code, answer); if asked.borrow().len() > before { break; } }
        let a = task(&id).at("liveAttempt").clone();
        at.push(a.i("retryAt") - a.i("at"));
        let t = task(&id);
        assert_eq!((summary(&id), t.at("liveAttempt").i("attempts")), ("First summary.".to_string(), n as i64 + 1), "{}", t.at("liveAttempt"));
        assert!(!t.at("liveAttempt").s("error").is_empty());
    }
    assert_eq!(at, [10 * MIN, 20 * MIN, 40 * MIN], "5 minutes after a summary; after a failure 10, then 20, then 40");
    // The panel says it is stale and why.
    let mut b = common::board::open(&w.root, 60);
    b.s.sel = id.clone(); b.load(); b.press(&["alt+t"]);
    let panel = b.text();
    assert!(panel.contains("First summary.") && panel.contains("stale: the summary helper failed"), "{panel}");
    // A call that works again: fresh, with its age, and the waits start over.
    sw::clock::advance(80 * MIN);
    tick(&id, &asked, 0, &says("Back on track."));
    assert_eq!((summary(&id), task(&id).at("liveAttempt").i("attempts")), ("Back on track.".to_string(), 0));
    b.load();
    let panel = b.text();
    assert!(regex::Regex::new(r"Back on track\.\n +0s ago").unwrap().is_match(&panel), "{panel}");
}

#[test]
fn off_with_none_and_never_for_a_task_at_rest() {
    for settings in [json!({ "summary.agent": "claude/haiku", "summary.live": "none" }), json!({ "summary.agent": "none" })] {
        let (_w, id) = under_way(settings);
        let asked = RefCell::new(vec![]);
        ends_turn(&id, "First.");
        tick(&id, &asked, 0, &says("x"));
        assert_eq!(asked.borrow().len(), 0);
    }
    // A helper this machine refuses to start (allow.agents): no call, and no summary job is wanted for it (it would
    // find nothing it can do, again and again). Allowed, it is.
    for (allow, wanted) in [("codex", false), ("claude", true)] {
        let (_w, id) = under_way(on());
        std::fs::write(sw::agents::models::catalog::path(), format!("[allow]\nagents = [\"{allow}\"]\n")).unwrap();
        ends_turn(&id, "First.");
        let asked = RefCell::new(vec![]);
        if !wanted { tick(&id, &asked, 0, &says("x")); }
        assert!(asked.borrow().is_empty() && sw::digest::live::due(&task(&id), sw::clock::now()));
        assert_eq!(sw::digest::run::wanted(&[task(&id)], sw::clock::now()), wanted, "allowed: {allow}");
    }
    {
        let (_w, id) = under_way(on());
        ends_turn(&id, "First.");
        patch(&id, |t| t.put("stage", "done")).unwrap();
        assert!(!sw::digest::live::due(&task(&id), sw::clock::now()));
    }
    // The count lives in the task's own record: with the journal off a summary is still due.
    let (_w, id) = under_way(json!({ "summary.agent": "claude/haiku", "board.journal": false }));
    ends_turn(&id, "First.");
    assert!(sw::digest::live::due(&task(&id), sw::clock::now()));
}
