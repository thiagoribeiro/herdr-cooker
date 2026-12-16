//! A task's timeline (journal/timeline.rs), read from the journal itself: once per process, then only the bytes added;
//! nothing read twice across a rotation, nothing at all to show another task; the newest kept per task with what is
//! left out said; begun anew when the journal is deleted; none with the journal off.
use crate::common;
use common::*;
use serde_json::json;
use sw::journal::{self, timeline};
use sw::json::*;
use sw::store::tasks::patch;

fn kinds(id: &str) -> Vec<String> { timeline::of(id, 200, |e| e.t("eventType")).unwrap().0 }
fn size() -> u64 { std::fs::metadata(journal::dir().join("events.jsonl")).map(|m| m.len()).unwrap_or(0) }

#[test]
fn a_timeline_reads_only_what_was_added_and_nothing_twice_across_a_rotation() {
    let w = world();
    let (a, b) = (w.add("A"), w.add("B"));
    patch(&a, |t| { t.put("stage", "working"); t.put("turnBy", "start"); }).unwrap();
    assert_eq!(kinds(&a), ["task.state_changed", "agent.started"], "tokens and the task's creation are not shown");
    // Another task: nothing more is read.
    let read = timeline::bytes_read();
    assert_eq!(kinds(&b), Vec::<String>::new());
    assert_eq!(timeline::bytes_read() - read, 0);
    // An event added: only its bytes are read.
    let was = size();
    patch(&b, |t| t.put("stage", "working")).unwrap();
    assert_eq!(kinds(&b).len(), 2);
    assert_eq!(timeline::bytes_read() - read, size() - was);
    // The file is put aside (rotated, journal.rs) and a new one begun: what was read of it is not read again.
    std::fs::rename(journal::dir().join("events.jsonl"), journal::dir().join("events-1.jsonl")).unwrap();
    let read = timeline::bytes_read();
    patch(&a, |t| t.put("stage", "approval")).unwrap();
    assert_eq!(kinds(&a), ["task.state_changed", "agent.started", "task.state_changed", "agent.turn_ended"]);
    assert_eq!(timeline::bytes_read() - read, size());
}

#[test]
fn the_newest_are_kept_per_task_in_the_order_they_happened_and_what_is_left_out_is_said() {
    let w = world();
    let id = w.add("Many");
    for n in 0..250 { patch(&id, |t| t.put("stage", if n % 2 == 0 { "approval" } else { "asks" })).unwrap(); }
    let (list, cut) = timeline::of(&id, 500, |_| ()).unwrap();
    assert_eq!((list.len(), cut), (200, true));
    assert_eq!(timeline::of(&id, 30, |_| ()).unwrap().0.len(), 30);
    // Written out of order by two processes: shown in the order they happened.
    let ev = |kind: &str, at: i64| { let mut e = journal::event(kind, Some(&task(&id)), json!({ "role": "board" })); e["occurredAt"] = json!(at); e };
    journal::write(&[ev("plan.approved", sw::clock::now() + 2000), ev("decision.requested", sw::clock::now() + 1000)]);
    assert_eq!(timeline::of(&id, 2, |e| e.t("eventType")).unwrap().0, ["decision.requested", "plan.approved"]);
    // A turn you typed is where you typed it, not where the board read it (at the turn's end).
    let mut typed = ev("human.intervened", sw::clock::now() + 9000);
    typed["at"] = json!(sw::clock::now() + 1500);
    journal::write(&[typed]);
    assert_eq!(timeline::of(&id, 3, |e| (e.t("eventType"), timeline::when(e))).unwrap().0.iter().map(|e| e.0.as_str()).collect::<Vec<_>>(), ["decision.requested", "human.intervened", "plan.approved"]);
}

#[test]
fn a_task_no_agent_is_on_any_more_keeps_its_timeline_and_last_summary_in_the_panel() {
    let w = world();
    let id = w.add("Done");
    patch(&id, |t| { t.put("stage", "working"); t.put("liveSummary", json!({ "at": 5, "body": { "summary": "It is merged." } })); }).unwrap();
    patch(&id, |t| t.put("stage", "done")).unwrap();
    let snap = sw::board::data::snap(&task(&id));
    assert!(!snap.at("timeline").arr("events").is_empty() && snap.at("live").s("summary") == "It is merged.", "{snap}");
}

#[test]
fn a_deleted_journal_is_read_anew_and_with_the_journal_off_there_is_no_timeline() {
    let w = world();
    let id = w.add("One");
    patch(&id, |t| t.put("stage", "working")).unwrap();
    assert_eq!(kinds(&id).len(), 2);
    journal::delete().unwrap();
    patch(&id, |t| t.put("stage", "approval")).unwrap();
    assert_eq!(kinds(&id), ["task.state_changed", "agent.turn_ended"], "the deleted events are gone from it too");
    sw::store::settings::change::set_value("board.journal", &json!(false), &sw::store::settings::lookup::Scope::you()).unwrap();
    assert!(timeline::of(&id, 30, |_| ()).is_none());
}
