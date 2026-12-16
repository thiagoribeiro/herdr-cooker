//! The board's own journal (docs/metrics.md): one JSON line per event in `journal/events.jsonl` in the data folder,
//! only appended to, under one lock so that every process can write; rotated when it grows, the oldest dropped, off
//! with `board.journal` and deleted with `herdr-cooker metrics --delete`. A line holds what happened (its type, the
//! task, the role, the model, the tokens it used) and never what was said: no prompt, no code, no secret.
pub mod context;
pub mod metrics;
pub mod observe;
pub mod timeline;

use crate::json::*;
use crate::store::files::{data_dir, with_lock_wait};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

/// What a line's shape is; a reader takes the lines of the versions it knows.
pub const SCHEMA: i64 = 1;
/// A file this big is put aside and a new one begun; this many put aside are kept.
const ROTATE_AT: u64 = 8 << 20;
const KEPT: usize = 8;
pub fn dir() -> PathBuf { data_dir().join("journal") }
fn file() -> PathBuf { dir().join("events.jsonl") }
pub fn on() -> bool { crate::store::settings::lookup::setting("board.journal", None) != json!(false) }

/// An event: its type and its own fields; the schema, the id and the time are added. `task`: the task it is about.
pub fn event(kind: &str, task: Option<&Obj>, fields: Value) -> Value {
    let mut e = json!({ "schemaVersion": SCHEMA, "eventId": crate::util::random_hex(8), "occurredAt": crate::clock::now(), "eventType": kind });
    if let Some(t) = task { e["taskId"] = t.at("id").clone(); e["repo"] = t.at("repo").clone(); }
    if let Value::Object(f) = fields { for (k, v) in f { e[k] = v; } }
    e
}
/// Appends the events, whole lines only: a line a crashed writer left half-written is ended first, so that it spoils
/// no other. Never fails the caller: the journal is a record, not part of the work.
pub fn write(events: &[Value]) {
    if events.is_empty() || !on() { return; }
    let _ = with_lock_wait("journal", 2000, || {
        fs::create_dir_all(dir())?;
        let f = file();
        let size = fs::metadata(&f).map(|m| m.len()).unwrap_or(0);
        if size >= ROTATE_AT { rotate(&f)?; }
        let mut out = OpenOptions::new().create(true).append(true).open(&f)?;
        let mut text = String::new();
        if size > 0 && size < ROTATE_AT && !ends_whole(&f, size) { text.push('\n'); }
        for e in events { text.push_str(&serde_json::to_string(e)?); text.push('\n'); }
        out.write_all(text.as_bytes())?;
        Ok(())
    });
}
fn ends_whole(f: &std::path::Path, size: u64) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let mut last = [0u8; 1];
    fs::File::open(f).and_then(|mut h| { h.seek(SeekFrom::Start(size - 1))?; h.read_exact(&mut last) }).map(|_| last[0] == b'\n').unwrap_or(true)
}
fn rotate(f: &std::path::Path) -> crate::err::Res<()> {
    fs::rename(f, dir().join(format!("events-{}.jsonl", crate::clock::now())))?;
    let mut old = files();
    old.pop();
    while old.len() > KEPT { let _ = fs::remove_file(old.remove(0)); }
    Ok(())
}
/// The journal's files, oldest first, the one written now last.
pub(crate) fn files() -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = fs::read_dir(dir()).map(|d| d.filter_map(|e| e.ok()).map(|e| e.path()).collect()).unwrap_or_default();
    all.retain(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("events-") && n.ends_with(".jsonl")));
    all.sort();
    all.push(file());
    all
}
/// Every event of the versions this reader knows, oldest first, and how many lines could not be read (a half-written
/// line, another version's).
pub fn read() -> (Vec<Value>, usize) {
    let (mut out, mut bad) = (vec![], 0);
    for f in files() { bad += read_from(&f, 0, &mut |v| out.push(v)).1; }
    (out, bad)
}
/// The events of one file from byte `off` on, whole lines only, each handed to `keep`: where the next read starts, and
/// how many lines could not be read. An `off` inside a line starts at the next one.
pub(crate) fn read_from(f: &std::path::Path, off: u64, keep: &mut dyn FnMut(Value)) -> (u64, usize) {
    use std::io::{Read, Seek, SeekFrom};
    let mut buf = vec![];
    let start = off.saturating_sub(1); // the byte before: a newline when `off` starts a line
    if fs::File::open(f).and_then(|mut h| { h.seek(SeekFrom::Start(start))?; h.read_to_end(&mut buf) }).is_err() { return (off, 0); }
    let first = match (off, buf.iter().position(|&b| b == b'\n')) { (0, _) => 0, (_, Some(i)) => i + 1, (_, None) => return (off, 0) };
    let whole = buf.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1).max(first);
    let mut bad = 0;
    for l in buf[first..whole].split(|&b| b == b'\n').filter(|l| !l.iter().all(|b| b.is_ascii_whitespace())) {
        match serde_json::from_slice::<Value>(l) { Ok(v) if v.i("schemaVersion") == SCHEMA => keep(v), _ => bad += 1 }
    }
    (start + whole as u64, bad)
}
/// The journal deleted, every file of it.
pub fn delete() -> crate::err::Res<()> { if dir().exists() { fs::remove_dir_all(dir())?; } Ok(()) }
