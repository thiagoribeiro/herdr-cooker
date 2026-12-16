//! The Watcher reads what the agent writes down before it asks a model: a tool or command running, from the saved
//! conversation (Claude, Codex, pi), is the row's line with no call; anything not clear (a question, a finished turn,
//! an error) goes to the screen as before; what was seen comes from where; and the journal counts the difference.
use crate::common;
use crate::watcher_pace::{watched, Watched};
use common::board::open;
use common::*;
use serde_json::json;
use std::io::Write;
use std::path::PathBuf;
use sw::agents::activity::{activity, line};
use sw::json::*;

/// The agent's conversation file, appended to; the task is told where it is.
fn say(x: &Watched, id: &str, lines: &[serde_json::Value]) -> PathBuf {
    let file = x.w.root.join(format!("{}.jsonl", id.replace('/', "-")));
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&file).unwrap();
    for l in lines { writeln!(f, "{l}").unwrap(); }
    sw::store::tasks::patch(id, |t| t.put("transcript", file.display().to_string())).unwrap();
    file
}
fn has(text: &str, re: &str) -> bool { regex::Regex::new(re).unwrap().is_match(text) }
fn ts() -> String { sw::clock::iso(sw::clock::now()) }
fn tool(name: &str, input: serde_json::Value) -> serde_json::Value { json!({ "type": "assistant", "timestamp": ts(), "message": { "id": "m", "role": "assistant", "stop_reason": "tool_use", "content": [{ "type": "tool_use", "name": name, "input": input }] } }) }
fn result() -> serde_json::Value { json!({ "type": "user", "timestamp": ts(), "message": { "role": "user", "content": [{ "type": "tool_result", "content": "ok" }] } }) }
fn ended() -> serde_json::Value { json!({ "type": "assistant", "timestamp": ts(), "message": { "id": "m2", "role": "assistant", "stop_reason": "end_turn", "content": [{ "type": "text", "text": "Done." }] } }) }
fn kinds(ty: &str) -> i64 { sw::journal::read().0.iter().filter(|e| e.s("eventType") == ty).map(|e| e.i("looks")).sum() }
fn answered(x: &Watched) { for i in 0..x.n() { if x.calls.borrow()[i].done.is_some() { let n = x.text(i).matches("\n--- ").count().saturating_sub(1).max(1); x.all(i, n); } } }
fn side(x: &Watched, id: &str) -> String { let mut b = open(&x.w.root, 44); b.s.sel = id.into(); b.load(); b.screen(120).join("\n") }

#[test]
fn a_tool_in_its_conversation_is_the_line_and_the_watcher_is_not_called_nor_asked_for_a_percent() {
    let x = watched(1, json!({ "watcher.progress": true })); // a setting an older version had: read without it
    say(&x, "proj/1", &[tool("Bash", json!({ "command": "cargo test" }))]);
    x.tick(0);
    assert_eq!(row("proj/1").s("note"), "Running `cargo test`", "the line is known before any call");
    let r = row("proj/1");
    assert_eq!((x.n(), r.at("progress").is_null(), r.at("watch").s("from")), (0, true, "transcript"), "{r:?}");
    // Where the line came from and how old it is stay said; there is no guess to label.
    let panel = side(&x, "proj/1");
    assert!(has(&panel, r"Seen +in its conversation, 0s ago") && !panel.contains("guess") && !panel.contains('%'), "{panel}");
    assert_eq!(sw::task_status::snapshot(&r).at("seen").s("from"), "transcript");
    // No call, whatever the screen says; each minute's look is counted as answered without one.
    x.screen("proj/1", "● Something else entirely\n");
    for s in [61, 122, 183, 244, 305] { x.tick(s); }
    assert_eq!((x.n(), kinds("watcher.called"), kinds("watcher.skipped")), (0, 0, 6));
    assert_eq!(row("proj/1").s("note"), "Running `cargo test`");
    assert!(sw::store::settings::show::problems(None).iter().all(|p| !p.contains("watcher.progress")), "{:?}", sw::store::settings::show::problems(None));
}

#[test]
fn later_lines_change_the_line_and_a_file_that_got_shorter_is_read_again() {
    let x = watched(1, json!({}));
    let f = say(&x, "proj/1", &[tool("Bash", json!({ "command": "cargo test" }))]);
    x.tick(0); assert_eq!(row("proj/1").s("note"), "Running `cargo test`");
    say(&x, "proj/1", &[result(), tool("Edit", json!({ "file_path": "src/main.rs" }))]);
    x.tick(5); assert_eq!(row("proj/1").s("note"), "Editing src/main.rs");
    say(&x, "proj/1", &[result()]);
    x.tick(10); assert_eq!(row("proj/1").s("note"), "Done: Editing src/main.rs");
    // Replaced by a shorter file (a new conversation under the same name): read from its tail, not from where it was.
    std::fs::write(&f, format!("{}\n", tool("Grep", json!({ "pattern": "todo" })))).unwrap();
    x.tick(15); assert_eq!(row("proj/1").s("note"), "Searching for todo");
}

#[test]
fn what_is_not_clear_goes_to_the_screen_as_before_and_a_question_is_never_hidden() {
    for (name, lines) in [
        ("a question", vec![tool("AskUserQuestion", json!({ "questions": [] }))]),
        ("a finished turn", vec![tool("Bash", json!({ "command": "ls" })), result(), ended()]),
        ("an error", vec![json!({ "type": "assistant", "isApiErrorMessage": true, "timestamp": ts(), "message": { "role": "assistant", "content": [{ "type": "text", "text": "API Error" }] } })]),
        ("a prompt that just went in", vec![json!({ "type": "user", "timestamp": ts(), "message": { "role": "user", "content": "go on" } })]),
    ] {
        let x = watched(1, json!({}));
        say(&x, "proj/1", &lines);
        x.tick(0);
        assert_eq!(x.n(), 1, "{name}: the screen Watcher looks");
        x.answer(0, r#"[{"n": 1, "msg": "editing the file", "progress": 20}]"#, 0, "");
        let r = row("proj/1");
        assert_eq!((r.s("note"), r.at("watch").s("from")), ("editing the file", "watcher"), "{name}");
        assert!(has(&side(&x, "proj/1"), r"Seen +Watcher's guess, 0s ago"), "{name}");
        assert_eq!(kinds("watcher.skipped"), 0, "{name}");
    }
    // With herdr saying the agent waits for you, the row still says so, whatever the conversation holds.
    let x = watched(1, json!({}));
    say(&x, "proj/1", &[tool("Bash", json!({ "command": "cargo test" }))]);
    x.status("proj/1", "blocked");
    x.tick(0);
    assert_eq!((x.n(), row("proj/1").s("state")), (0, "blocked"));
}

#[test]
fn with_events_on_a_recent_quiet_conversation_costs_no_call_and_a_question_or_an_old_one_still_does() {
    let prompt = || json!({ "type": "user", "timestamp": ts(), "message": { "role": "user", "content": "go on" } });
    type Lines = Box<dyn Fn() -> Vec<serde_json::Value>>;
    let cases: [(&str, Lines, usize); 5] = [("a prompt that just went in", Box::new(move || vec![prompt()]), 0),
        ("a finished turn", Box::new(|| vec![tool("Bash", json!({ "command": "ls" })), result(), ended()]), 0),
        ("a question", Box::new(|| vec![tool("AskUserQuestion", json!({ "questions": [] }))]), 1), ("no conversation file", Box::new(Vec::new), 1),
        ("an API error", Box::new(|| vec![json!({ "type": "assistant", "isApiErrorMessage": true, "timestamp": ts(), "message": { "role": "assistant", "content": [{ "type": "text", "text": "API Error" }] } })]), 1)];
    for (name, lines, calls) in cases {
        let x = watched(1, json!({ "watcher.events": true }));
        let lines = lines();
        if !lines.is_empty() { say(&x, "proj/1", &lines); }
        for s in [0, 61, 122] { x.tick(s); }
        assert_eq!(x.n(), calls, "{name}");
        assert_eq!(kinds("watcher.skipped") > 0, calls == 0, "{name}");
    }
}

#[test]
fn with_events_on_a_conversation_quiet_for_ten_minutes_is_looked_at_again() {
    let x = watched(1, json!({ "watcher.events": true }));
    say(&x, "proj/1", &[tool("Bash", json!({ "command": "ls" }))]);
    x.tick(0); assert_eq!((x.n(), row("proj/1").s("note")), (0, "Running `ls`"));
    say(&x, "proj/1", &[json!({ "type": "user", "timestamp": ts(), "message": { "role": "user", "content": "go on" } })]);
    x.tick(61); assert_eq!((x.n(), row("proj/1").s("note")), (0, "Running `ls`"), "no call, and the line it had stays");
    // An agent that has written nothing for ten minutes is not left alone for good: the Watcher looks as it did before.
    sw::clock::advance(11 * 60_000);
    x.tick(700); assert_eq!(x.n(), 1);
}

#[test]
fn by_default_no_call_is_made_only_to_guess_a_percent_and_a_calls_tokens_are_journaled() {
    let x = watched(1, json!({}));
    say(&x, "proj/1", &[tool("Bash", json!({ "command": "cargo test" }))]);
    for s in [0, 61, 122, 305, 610] { x.tick(s); }
    assert_eq!((x.n(), row("proj/1").s("note")), (0, "Running `cargo test`"), "the line is the conversation's, and no call guesses a percent");
    // A line that is not clear goes to the screen; the call's envelope gives its tokens, journaled for the watcher.
    say(&x, "proj/1", &[result(), ended()]);
    x.tick(700); assert_eq!(x.n(), 1);
    assert!(x.calls.borrow()[0].cmd.args.windows(2).any(|a| a == ["--output-format", "json"]), "claude answers in its envelope");
    x.answer(0, r#"{"type":"result","result":"[{\"n\": 1, \"msg\": \"finishing up\", \"progress\": 90}]","usage":{"input_tokens":900,"cache_creation_input_tokens":0,"cache_read_input_tokens":4000,"output_tokens":40}}"#, 0, "");
    assert_eq!(row("proj/1").s("note"), "finishing up");
    let m = sw::journal::metrics::report(0, "", "");
    assert_eq!((m.at("roles").at("watcher").i("input"), m.at("roles").at("watcher").i("cacheRead"), m.at("roles").at("watcher").i("total")), (900, 4000, 4940), "{m}");
}

#[test]
fn a_line_that_stops_being_clear_is_looked_at_on_the_screen_even_when_the_screen_did_not_change() {
    let x = watched(1, json!({}));
    say(&x, "proj/1", &[tool("Bash", json!({ "command": "cargo test" }))]);
    x.tick(0); assert_eq!(x.n(), 0, "a clear line: no look");
    say(&x, "proj/1", &[result(), ended()]);
    x.tick(61);
    assert_eq!(x.n(), 1, "the old line is replaced by the Watcher's look");
    x.answer(0, r#"[{"n": 1, "msg": "finishing up"}]"#, 0, "");
    assert_eq!((row("proj/1").s("note"), task("proj/1").at("watch").s("from")), ("finishing up", "watcher"));
}

#[test]
fn codex_and_pi_say_the_same_and_other_programs_have_no_reader() {
    let w = world();
    let dir = w.root.clone();
    let write = |name: &str, lines: &[serde_json::Value]| { let f = dir.join(name); std::fs::write(&f, lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap(); f };
    let codex = write("codex.jsonl", &[json!({ "type": "response_item", "timestamp": ts(), "payload": { "type": "function_call", "name": "exec_command", "arguments": "{\"cmd\":\"cargo build\"}" } })]);
    assert_eq!(activity("codex", &codex, line).unwrap().as_deref(), Some("Running `cargo build`"));
    let codex = write("codex2.jsonl", &[json!({ "type": "event_msg", "timestamp": ts(), "payload": { "type": "task_complete" } })]);
    assert_eq!(activity("codex", &codex, line).unwrap(), None);
    // Codex 0.172 writes every command as a script: `text(await tools.exec_command({cmd:"..."}))`, a custom tool named `exec`.
    let script = |input: &str| json!({ "type": "response_item", "timestamp": ts(), "payload": { "type": "custom_tool_call", "name": "exec", "input": input } });
    let c3 = write("codex3.jsonl", &[script("text(await tools.exec_command({cmd:\"cargo test --quiet\",\"max_output_tokens\":2000}));\n")]);
    assert_eq!(activity("codex", &c3, line).unwrap().as_deref(), Some("Running `cargo test --quiet`"));
    let c4 = write("codex4.jsonl", &[script("const x = 1;"), json!({ "type": "response_item", "timestamp": ts(), "payload": { "type": "custom_tool_call_output", "output": "ok" } })]);
    assert_eq!(activity("codex", &c4, line).unwrap().as_deref(), Some("Done: Running a command"));
    // A question is answered at once ({"accepted":true}) and stays a question: no line, the screen is looked at.
    let ask = json!({ "type": "response_item", "timestamp": ts(), "payload": { "type": "function_call", "name": "request_user_input_async", "arguments": "{}" } });
    let c5 = write("codex5.jsonl", &[ask, json!({ "type": "response_item", "timestamp": ts(), "payload": { "type": "function_call_output", "output": "{\"accepted\":true}" } })]);
    assert_eq!(activity("codex", &c5, line).unwrap(), None);
    let pi = write("pi.jsonl", &[json!({ "type": "message", "timestamp": ts(), "message": { "role": "assistant", "stopReason": "toolUse", "content": [{ "type": "toolCall", "name": "edit", "arguments": { "path": "a.rs" } }] } }), json!({ "type": "message", "timestamp": ts(), "message": { "role": "toolResult" } })]);
    assert_eq!(activity("pi", &pi, line).unwrap().as_deref(), Some("Done: Editing a.rs"));
    assert!(activity("opencode", &pi, line).is_none() && activity("claude", &dir.join("none.jsonl"), line).is_none());
}

#[test]
fn a_hand_written_journal_gives_the_watchers_calls_per_agent_hour_and_none_without_working_time() {
    let _w = world();
    let event = |ty: &str, at: i64, f: serde_json::Value| { let mut e = sw::journal::event(ty, None, f); e["occurredAt"] = json!(at); e };
    let task = |ty: &str, at: i64, f: serde_json::Value| { let mut e = event(ty, at, f); e["taskId"] = json!("proj/1"); e };
    sw::journal::write(&[event("watcher.called", 1000, json!({ "role": "watcher", "looks": 3 })), event("watcher.skipped", 1100, json!({ "role": "watcher", "looks": 5 }))]);
    let r = sw::journal::metrics::report(0, "", "");
    assert_eq!((r.at("watcher").i("calls"), r.at("watcher").i("looks"), r.at("watcher").i("skipped"), r.at("watcher").at("callsPerAgentHour").is_null()), (1, 3, 5, true), "no working time: unknown, not 0");
    sw::journal::write(&[task("task.created", 2000, json!({})), task("task.state_changed", 2000, json!({ "to": "working" })), task("task.merged", 2000 + 3_600_000, json!({}))]);
    let r = sw::journal::metrics::report(0, "", "");
    let w = r.at("watcher");
    assert_eq!((w.f("agentHours"), w.f("callsPerAgentHour"), w.f("looksPerAgentHour")), (1.0, 1.0, 3.0), "{w}");
    assert!(sw::journal::metrics::say(&r).contains("5 more answered from the agents' conversations"));
    assert!(sw::journal::metrics::report(0, "", "proj/1").at("watcher").is_null());
}

/// Ten minutes of five-second ticks on a screen that changes every minute, the helper answering at once.
fn ten_minutes(x: &Watched, from: i64) {
    let words = ["alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel", "india", "juliet", "kilo", "lima"];
    for s in (from..from + 600).step_by(5) {
        if s % 60 == 0 { for i in 1..=4 { x.screen(&format!("proj/{i}"), &format!("● {} {}\n", words[(s / 60) as usize % 12], i)); } }
        x.tick(s); answered(x);
    }
}

#[test]
fn the_watchers_looks_per_agent_hour_fall_when_the_conversations_are_read_first() {
    let x = watched(4, json!({}));
    let calls = || sw::journal::read().0.iter().filter(|e| e.s("eventType") == "watcher.called").count() as i64;
    ten_minutes(&x, 0); // before: no agent has a readable conversation
    let (calls0, looks0) = (calls(), kinds("watcher.called"));
    assert!(calls0 > 0 && kinds("watcher.skipped") == 0);
    // after: two of the four are in the middle of a command
    for i in 1..=2 { say(&x, &format!("proj/{i}"), &[tool("Bash", json!({ "command": "cargo test" }))]); }
    ten_minutes(&x, 600);
    let (calls1, looks1) = (calls() - calls0, kinds("watcher.called") - looks0);
    let hours = 4.0 * 10.0 / 60.0;
    eprintln!("watcher, 4 agents x 10 minutes of fake time: before {calls0} calls / {looks0} looks = {:.1} looks per agent-hour; after {calls1} calls / {looks1} looks = {:.1} per agent-hour, {} looks answered from conversations", looks0 as f64 / hours, looks1 as f64 / hours, kinds("watcher.skipped"));
    assert!(looks1 < looks0 && calls1 <= calls0, "{looks1} < {looks0}");
    assert!(kinds("watcher.skipped") > 0);
    assert_eq!(row("proj/1").s("note"), "Running `cargo test`");
    assert_ne!(row("proj/3").s("note"), "Running `cargo test`");
}

#[test]
fn with_events_on_four_agents_that_just_got_a_prompt_cost_no_call_in_ten_minutes_and_off_they_do() {
    for events in [false, true] {
        let x = watched(4, json!({ "watcher.events": events }));
        for i in 1..=4 { say(&x, &format!("proj/{i}"), &[json!({ "type": "user", "timestamp": ts(), "message": { "role": "user", "content": "go on" } })]); }
        ten_minutes(&x, 0);
        let (called, skipped) = (sw::journal::read().0.iter().filter(|e| e.s("eventType") == "watcher.called").count(), kinds("watcher.skipped"));
        eprintln!("watcher, 4 agents x 10 minutes, watcher.events={events}: {called} calls, {skipped} looks answered from conversations");
        assert_eq!((called > 0, skipped > 0), (!events, events));
    }
}

#[test]
fn what_the_conversation_said_before_this_turn_began_is_not_its_line_and_the_quiet_line_does_not_show_it() {
    let x = watched(1, json!({}));
    // A command from before the agent was set going on what it does now.
    sw::store::tasks::patch("proj/1", |t| { t.put("since", sw::clock::now() + 60_000); t.put("workAt", 0); t.put("watch", serde_json::Value::Null); }).unwrap();
    say(&x, "proj/1", &[tool("Bash", json!({ "command": "rm -rf old" }))]);
    x.tick(0);
    let r = row("proj/1");
    assert!(!r.s("note").contains("rm -rf old") && r.at("watch").s("from") != "transcript", "{r:?}");
    assert_eq!(x.n(), 1, "its screen is looked at instead");
    assert_eq!(sw::status_kept::quiet_line(&task("proj/1"), "agent", sw::state::began(&task("proj/1"), "agent"), sw::clock::now()), "Just started");
}
