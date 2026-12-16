//! What an agent is doing, kept across a restart (agents/activity.rs): the keeper that reads the conversations writes
//! where it read each to and what it said, outside the lock and a batch at a time; a board started again goes on from
//! there, even past a stretch longer than the tail a new file is read from; a mark that cannot be written leaves the
//! reading as it was; a command or a hook that takes the housekeeping turn does not stop the keeper from keeping them.
use crate::common;
use common::*;
use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use sw::agents::activity::{activity, flush, forget, Activity, Doing};

fn ts() -> String { sw::clock::iso(sw::clock::now()) }
fn asks() -> Value { json!({ "type": "assistant", "timestamp": ts(), "message": { "id": "q", "role": "assistant", "stop_reason": "tool_use", "content": [{ "type": "tool_use", "name": "AskUserQuestion", "input": {} }] } }) }
fn tool(cmd: &str) -> Value { json!({ "type": "assistant", "timestamp": ts(), "message": { "id": "t", "role": "assistant", "stop_reason": "tool_use", "content": [{ "type": "tool_use", "name": "Bash", "input": { "command": cmd } }] } }) }
/// Words on the way to its next step: what was clear stays.
fn words(n: usize) -> Vec<Value> { (0..n).map(|i| json!({ "type": "assistant", "timestamp": ts(), "message": { "id": format!("w{i}"), "role": "assistant", "content": [{ "type": "text", "text": "x".repeat(1000) }] } })).collect() }
fn add(f: &Path, lines: &[Value]) { let mut h = std::fs::OpenOptions::new().create(true).append(true).open(f).unwrap(); for l in lines { writeln!(h, "{l}").unwrap(); } }
fn now_of(f: &Path) -> Activity { activity("claude", f, |a| a.clone()).unwrap() }
fn kept() -> usize { std::fs::read_dir(sw::store::files::data_dir().join("activity")).map(|d| d.count()).unwrap_or(0) }

#[test]
fn a_restart_with_no_new_line_says_the_same_even_past_a_stretch_longer_than_the_tail() {
    let w = world();
    sw::clock::set(Some(2_000_000_000_000));
    forget();
    let f = w.root.join("conv.jsonl");
    // It asks you, then writes more than the tail a new file is read from, none of it a step.
    add(&f, &[asks()]);
    let asked = now_of(&f);
    add(&f, &words(800));
    assert!(std::fs::metadata(&f).unwrap().len() > sw::agents::read_turn::TAIL);
    assert_eq!(now_of(&f), asked);
    assert_eq!(asked.doing, Doing::Asks);
    // The keeper writes its marks; a board started again goes on from them: the same question, tool, detail and time.
    assert_eq!(flush(), None);
    forget();
    assert_eq!(now_of(&f), asked);
    // With nothing kept it would read only the tail, and the question is not in it.
    forget();
    std::fs::remove_dir_all(sw::store::files::data_dir().join("activity")).unwrap();
    assert_eq!(now_of(&f).doing, Doing::Unclear, "what a board without the mark sees");
    // A stretch longer than the tail after the restart, then a command: read from the mark, it is the line.
    add(&f, &words(800)); add(&f, &[tool("cargo test")]);
    let a = now_of(&f);
    assert_eq!((a.doing, a.detail.as_str()), (Doing::Tool, "cargo test"));
}

#[test]
fn the_keeper_keeps_the_marks_whoever_took_the_housekeeping_turn_and_a_write_that_fails_reads_on() {
    let w = world();
    sw::clock::set(Some(2_000_000_000_000));
    forget();
    let f = w.root.join("conv.jsonl");
    add(&f, &[tool("cargo build")]);
    let _ = now_of(&f);
    // A command or a hook takes the housekeeping turn, with nothing of its own read: the keeper still keeps its marks.
    sw::housekeeping::housekeeping(&w.socket, sw::housekeeping::Force::Yes);
    assert_eq!(kept(), 0);
    sw::keeper::tick_once(&w.socket, true);
    assert_eq!(kept(), 1);
    // At most every 30 seconds.
    add(&f, &[tool("cargo test")]); let _ = now_of(&f);
    assert_eq!(flush(), None);
    // A folder that cannot be written: the reading goes on, the error is said, the mark waits for the next write.
    let dir = sw::store::files::data_dir().join("activity");
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    sw::clock::advance(31_000);
    add(&f, &[tool("cargo fmt")]);
    assert_eq!(now_of(&f).detail, "cargo fmt");
    assert!(flush().is_some_and(|e| e.contains("activity mark not kept")));
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    sw::clock::advance(31_000);
    assert_eq!(flush(), None);
    forget();
    assert_eq!(now_of(&f).detail, "cargo fmt");
}
