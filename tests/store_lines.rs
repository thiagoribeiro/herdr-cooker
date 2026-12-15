//! JSON Lines files with a bad line in them: the valid rows stay readable, a position is a physical line, the evidence of
//! a bad line is kept, and the inbox cursor neither hides nor repeats a message across good/bad/good lines.
use crate::common;
use common::*;
use serde_json::json;
use std::path::Path;
use sw::store::files::{append_line, dir_of, read_lines, read_rows};
use sw::store::inbox::{pending_text, queue_text, take_text, untake_text};

fn texts(v: &[serde_json::Value]) -> Vec<String> { v.iter().map(|m| m["text"].as_str().unwrap().to_string()).collect() }
fn inbox(id: &str) -> std::path::PathBuf { dir_of(id).join("inbox.jsonl") }
fn evidence(file: &Path) -> Vec<Vec<u8>> {
    let name = format!("{}.corrupt-", file.file_name().unwrap().to_string_lossy());
    let mut v: Vec<Vec<u8>> = std::fs::read_dir(file.parent().unwrap()).unwrap().map(|e| e.unwrap().path()).filter(|p| p.file_name().unwrap().to_string_lossy().starts_with(&name)).map(|p| std::fs::read(p).unwrap()).collect();
    v.sort(); v
}
fn say(id: &str, t: &str) { queue_text(id, t, Default::default()).unwrap(); }
/// A line put straight into the inbox, as a crash or another program leaves it.
fn raw(id: &str, s: &str) { use std::io::Write; std::fs::OpenOptions::new().append(true).create(true).open(inbox(id)).unwrap().write_all(s.as_bytes()).unwrap(); }

#[test]
fn good_bad_good_keeps_both_good_rows_with_their_physical_positions_and_the_bad_one_as_evidence() {
    let w = world();
    let f = w.root.join("rows.jsonl");
    std::fs::write(&f, "{\"n\":1}\nnot json\n\n{\"n\":3}\n{\"n\":4}").unwrap();
    let r = read_rows(&f);
    assert_eq!(r.rows.iter().map(|(at, v)| (*at, v["n"].as_i64().unwrap())).collect::<Vec<_>>(), vec![(0, 1), (3, 3), (4, 4)], "a blank line is a position too");
    assert_eq!((r.bad, r.end), (vec![1], 4), "the line without its newline is at `end`");
    assert_eq!(read_lines(&f).len(), 3);
    assert_eq!(evidence(&f), vec![b"not json".to_vec()]);
    read_lines(&f);
    assert_eq!(evidence(&f).len(), 1, "polling again keeps nothing more");
    std::fs::write(&f, "").unwrap();
    assert_eq!((read_rows(&f).end, read_lines(&f).len()), (0, 0));
    assert_eq!(read_rows(&w.root.join("none.jsonl")).end, 0);
}

#[test]
fn a_line_added_after_a_cut_short_one_is_on_a_line_of_its_own() {
    let w = world();
    let f = w.root.join("torn.jsonl");
    std::fs::write(&f, "{\"n\":1}\n{\"n\":2,\"x\":\"cu").unwrap();
    assert_eq!(read_rows(&f).end, 1);
    append_line(&f, &json!({ "n": 3 })).unwrap();
    assert_eq!(read_lines(&f).iter().map(|v| v["n"].as_i64().unwrap()).collect::<Vec<_>>(), vec![1, 3]);
    let r = read_rows(&f);
    assert_eq!((r.bad, r.end), (vec![1], 3), "the torn bytes keep their position");
    assert_eq!(evidence(&f), vec![b"{\"n\":2,\"x\":\"cu".to_vec()]);
    append_line(&f, &json!({ "n": 4 })).unwrap();
    assert_eq!(std::fs::read_to_string(&f).unwrap().lines().count(), 4, "a whole file takes no extra newline");
}

#[test]
fn the_inbox_cursor_is_a_position_and_never_hides_or_repeats_a_message() {
    let w = world();
    let id = w.add("Talk");
    say(&id, "one");
    raw(&id, "garbage\n");
    say(&id, "two");
    assert_eq!(texts(&pending_text(&id)), ["one", "two"]);
    assert_eq!(texts(&take_text(&id).unwrap()), ["one", "two"]);
    assert!(take_text(&id).unwrap().is_empty() && pending_text(&id).is_empty());
    // A bad line after the cursor, then good ones: only the good ones come, once.
    raw(&id, "{broken\n");
    say(&id, "three");
    raw(&id, "\n");
    say(&id, "four");
    assert_eq!(texts(&take_text(&id).unwrap()), ["three", "four"]);
    assert!(take_text(&id).unwrap().is_empty());
    assert_eq!(read_rows(&inbox(&id)).bad, vec![1, 3]);
    assert_eq!(evidence(&inbox(&id)), vec![b"garbage".to_vec(), b"{broken".to_vec()]);
    // Taken back across the bad lines: exactly the last two return.
    untake_text(&id, 2).unwrap();
    assert_eq!(texts(&pending_text(&id)), ["three", "four"]);
    untake_text(&id, 3).unwrap();
    assert_eq!(texts(&take_text(&id).unwrap()), ["one", "two", "three", "four"]);
    untake_text(&id, 0).unwrap();
    assert!(pending_text(&id).is_empty());
}

#[test]
fn a_cut_short_inbox_tail_is_neither_taken_nor_passed_until_it_is_a_whole_line() {
    let w = world();
    let id = w.add("Talk");
    say(&id, "one");
    raw(&id, "{\"text\":\"tw");
    assert_eq!(texts(&take_text(&id).unwrap()), ["one"]);
    assert!(pending_text(&id).is_empty());
    raw(&id, "o\",\"at\":1}\n"); // the line was only still being written: it is whole now
    assert_eq!(texts(&take_text(&id).unwrap()), ["two"]);
    // One that stays cut short: the next message lands on its own line, past it.
    raw(&id, "{\"text\":\"lost");
    say(&id, "three");
    assert_eq!(texts(&take_text(&id).unwrap()), ["three"]);
    assert!(take_text(&id).unwrap().is_empty());
}

#[test]
fn an_inbox_offset_that_is_corrupt_replays_nothing_and_hides_nothing() {
    let w = world();
    let id = w.add("Talk");
    say(&id, "one");
    take_text(&id).unwrap();
    say(&id, "two");
    let off = dir_of(&id).join("inbox.offset");
    std::fs::write(&off, "{cut").unwrap();
    assert!(take_text(&id).is_err(), "no guess at where it was");
    assert!(untake_text(&id, 1).is_err());
    assert_eq!(texts(&pending_text(&id)), ["one", "two"], "what waits is never reported as empty");
    assert_eq!(std::fs::read(&off).unwrap(), b"{cut");
    std::fs::write(&off, "1").unwrap();
    assert_eq!(texts(&take_text(&id).unwrap()), ["two"]);
    std::fs::write(&off, "99").unwrap(); // more than the file has: clamped, and put right
    assert!(take_text(&id).unwrap().is_empty());
    say(&id, "three");
    assert_eq!(texts(&take_text(&id).unwrap()), ["three"]);
}

#[test]
fn who_said_what_survives_a_bad_line_in_its_record() {
    let w = world();
    let id = w.add("Talk");
    sw::store::said_by::note_person(&id, "you", "first words");
    raw_to(&dir_of(&id).join("said-by.jsonl"), "oops\n");
    sw::store::said_by::note_person(&id, "coordinator", "second words");
    let by: Vec<_> = sw::store::said_by::people(&id).into_iter().map(|(b, t, _)| (b, t)).collect();
    assert_eq!(by, vec![("you".to_string(), "first words".to_string()), ("coordinator".to_string(), "second words".to_string())]);
}
fn raw_to(f: &Path, s: &str) { use std::io::Write; std::fs::OpenOptions::new().append(true).open(f).unwrap().write_all(s.as_bytes()).unwrap(); }
