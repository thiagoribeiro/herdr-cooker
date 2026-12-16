//! Turns typed straight into the agent's own box (flow/typed.rs): noted once from its conversation, with when the
//! conversation has them, whatever reads them again (a restart), in the order the agent had them; the same words twice
//! are two turns; long words are kept cut but known whole; what the board typed is not yours; the reviewer's own
//! conversation is never read for them.
use crate::common;
use common::*;
use serde_json::{json, Value};
use sw::json::*;
use sw::store::said_by::people;

const T0: i64 = 2_000_000_000_000;
fn at(s: i64) -> String { sw::clock::iso(T0 + s * 1000) }
fn you(s: i64, text: &str) -> Value { json!({ "type": "user", "timestamp": at(s), "message": { "role": "user", "content": text } }) }
fn them(s: i64, text: &str) -> Value { json!({ "type": "assistant", "timestamp": at(s), "message": { "id": format!("m{s}"), "role": "assistant", "content": [{ "type": "text", "text": text }], "stop_reason": "end_turn" } }) }
/// A task whose agent is Claude, on conversation `session`, written as `rows`.
fn on(w: &World, session: &str, rows: &[Value]) -> String {
    let id = w.add("Format v2");
    sw::store::tasks::patch(&id, |t| { t.put("agent", "claude"); t.put("session", session); t.put("stage", "working"); }).unwrap();
    jsonl(&claude_log(session), rows);
    id
}
fn write(session: &str, rows: &[Value]) { jsonl(&claude_log(session), rows); }
fn take(id: &str) -> Vec<i64> { sw::flow::typed::take(&task(id)) }
fn words(id: &str) -> Vec<(String, i64)> { people(id).into_iter().map(|(_, w, at)| (w, at)).collect() }

#[test]
fn a_typed_turn_is_noted_once_even_read_again_after_a_restart_and_in_the_order_the_agent_had_it() {
    let w = world();
    sw::clock::set(Some(T0 + 60_000));
    let mut rows = vec![you(0, "Use v3."), them(1, "On it."), you(20, "Also add a test.")];
    let id = on(&w, "s1", &rows);
    assert_eq!(take(&id), [T0, T0 + 20_000]);
    // Read again (the board started again, the same turn read at its end and before a hand-over): nothing twice.
    assert_eq!(take(&id), Vec::<i64>::new());
    // A line written out of order (a program that keeps what is typed while it works writes it when it takes it).
    rows.push(you(10, "Keep the old name."));
    write("s1", &rows);
    assert_eq!(take(&id), [T0 + 10_000]);
    assert_eq!(words(&id), [("Use v3.".into(), T0), ("Keep the old name.".into(), T0 + 10_000), ("Also add a test.".into(), T0 + 20_000)]);
    assert!(sw::delegate::brief::brief(&task(&id), "").contains("Keep the old name."));
}

#[test]
fn the_same_words_twice_are_two_turns_and_long_words_are_cut_only_where_they_are_kept() {
    let w = world();
    sw::clock::set(Some(T0 + 60_000));
    let long = format!("{} end", "word ".repeat(400)); // 2004 characters
    let id = on(&w, "s2", &[you(0, "yes"), them(1, "Done one."), you(30, "yes"), them(31, "Done two."), you(40, &long)]);
    assert_eq!(take(&id).len(), 3);
    assert_eq!(take(&id).len(), 0);
    let said = words(&id);
    assert_eq!(said.iter().filter(|(w, _)| w == "yes").count(), 2);
    let kept = &said.iter().find(|(w, _)| w.starts_with("word")).unwrap().0;
    assert_eq!(kept.chars().count(), 1500, "the words kept are cut");
    // The noted line knows the whole text: its sum is of all of it, so a read of the same turn matches it.
    let line = std::fs::read_to_string(sw::store::files::dir_of(&id).join("said-by.jsonl")).unwrap();
    assert!(line.contains(&format!("\"sum\":\"{}\"", sw::store::said_by::sum(&long))), "{line}");
}

#[test]
fn what_the_board_typed_is_not_yours_but_the_same_words_out_of_its_window_are() {
    let w = world();
    let id = w.add("Format v2");
    sw::store::tasks::patch(&id, |t| { t.put("agent", "claude"); t.put("session", "s3"); t.put("stage", "working"); }).unwrap();
    // The board types "continue" at T0; the conversation has it a second later: the board's.
    sw::clock::set(Some(T0));
    sw::store::said_by::note_board(&id, "continue");
    sw::clock::set(Some(T0 + 3_600_000));
    // An hour later you type the same word into the box yourself: out of the board's window, yours.
    write("s3", &[you(1, "continue"), them(2, "Going on."), you(3600, "continue")]);
    assert_eq!(take(&id), [T0 + 3_600_000]);
    assert_eq!(words(&id), [("continue".into(), T0 + 3_600_000)]);
    // Its chat names who said each.
    let talk = sw::flow::talk::task_talk(&task(&id), 10, 100);
    assert_eq!(talk.arr("list").iter().filter(|m| m.s("text") == "continue").map(|m| m.t("who")).collect::<Vec<_>>(), ["board", "you"]);
}

#[test]
fn the_reviewers_conversation_is_never_read_for_typed_turns() {
    let w = world();
    sw::clock::set(Some(T0 + 60_000));
    let id = on(&w, "agent-s", &[you(0, "Use v3.")]);
    sw::store::tasks::patch(&id, |t| { t.put("stage", "reviewing"); t.put("reviewSession", "review-s"); t.obj_mut("link").put("reviewer", json!({ "kind": "claude" })); }).unwrap();
    write("review-s", &[you(5, "Look at f.txt first.")]);
    assert_eq!(take(&id), [T0]);
    assert!(words(&id).iter().all(|(w, _)| w != "Look at f.txt first."));
}
