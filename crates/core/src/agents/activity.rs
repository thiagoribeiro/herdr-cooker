//! What an agent is doing right now, read from its own saved conversation (Claude, Codex, pi): the last tool or command
//! it started, whether the result came back, whether it asks you or has finished, and when. Read a little at a time:
//! the bytes written since the last look, kept per file. Nothing here decides a task's state; the Watcher only asks
//! for words (`line`) and goes to the screen when there are none. Where each file was read to, and what it said, is
//! kept on disk too (`flush`, by the keeper that reads them), so that a board started again goes on from there.
use super::read_turn::{claude_ends, claude_error, codex_event, pi_ends, when, Codex, TAIL};
use crate::json::*;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Doing {
    /// A tool or command was started and has not answered yet.
    Tool,
    /// A tool answered: the model is on its next step.
    After,
    /// It asks you something (a question, a plan to approve).
    Asks,
    /// It ended its turn.
    Finished,
    /// An error (a provider's, or a turn that ended in one): never taken for quiet.
    Failed,
    /// A prompt just went in or an interruption: nothing clear to say.
    #[default]
    Unclear,
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Activity { pub doing: Doing, pub tool: String, pub detail: String, pub at: i64 }
impl Activity {
    fn to(&mut self, doing: Doing, ts: &Value) { self.doing = doing; let at = when(ts); if at != 0 { self.at = at; } }
    fn tool(&mut self, name: &str, input: &Value, ts: &Value) {
        if ASKING.contains(&name) { return self.to(Doing::Asks, ts); }
        self.to(Doing::Tool, ts);
        self.tool = name.to_string();
        // The one input that says what it works on, whichever program wrote it.
        self.detail = ["command", "cmd", "file_path", "path", "pattern", "description"].iter().find_map(|k| input.so(k).map(crate::text::squash)).unwrap_or_default();
    }
}

/// The tools with which an agent asks you something: its call is answered at once or waits, either way it is a question.
const ASKING: [&str; 3] = ["AskUserQuestion", "ExitPlanMode", "request_user_input_async"];

fn step_claude(a: &mut Activity, e: &Value) {
    if e.b("isSidechain") { return; }
    let (m, ts) = (e.at("message"), e.at("timestamp"));
    match e.s("type") {
        "assistant" if claude_error(e) => a.to(Doing::Failed, ts),
        "assistant" => match m.arr("content").iter().find(|c| c.s("type") == "tool_use") {
            Some(c) => a.tool(c.s("name"), c.at("input"), ts),
            None if claude_ends(m, false) => a.to(Doing::Finished, ts),
            None => {} // text or thinking on the way to its next step: what was clear stays
        },
        "user" => a.to(if m.arr("content").iter().any(|c| c.s("type") == "tool_result") { Doing::After } else { Doing::Unclear }, ts),
        _ => {}
    }
}
fn step_codex(a: &mut Activity, e: &Value) {
    let (p, ts) = (e.at("payload"), e.at("timestamp"));
    if let Some(ev) = codex_event(e) { return a.to(match ev { Codex::Final => Doing::Finished, Codex::Error => Doing::Failed, Codex::Complete if p.b("error") => Doing::Failed, Codex::Complete => Doing::Finished, _ => Doing::Unclear }, ts); }
    if e.s("type") != "response_item" { return; }
    match p.s("type") {
        "function_call" => a.tool(p.s("name"), &serde_json::from_str(p.s("arguments")).unwrap_or_default(), ts),
        "local_shell_call" => a.tool("shell", &json!({ "command": p.at("action").arr("command").iter().map(text).collect::<Vec<_>>().join(" ") }), ts),
        // Codex's own scripts: `text(await tools.exec_command({cmd:"cargo test"}))`; the tool and its command are in the text.
        "custom_tool_call" => {
            let input = p.s("input");
            let called = crate::re!(r"tools\.(\w+)\(").captures(input).map(|c| c.get(1).map_or("", |m| m.as_str()));
            let cmd = crate::re!(r#"\bcmd:\s*("(?:[^"\\]|\\.)*")"#).captures(input).and_then(|c| serde_json::from_str::<String>(&c[1]).ok());
            a.tool(called.unwrap_or(p.s("name")), &json!({ "command": cmd }), ts)
        }
        // A question's call is answered at once ({"accepted":true}): it stays a question until the agent goes on.
        t if t.ends_with("_output") => if a.doing != Doing::Asks { a.to(Doing::After, ts) },
        "message" if p.s("role") == "user" => a.to(Doing::Unclear, ts),
        _ => {}
    }
}
fn step_pi(a: &mut Activity, e: &Value) {
    let (m, ts) = (e.at("message"), e.at("timestamp"));
    if e.s("type") != "message" { return; }
    match m.s("role") {
        "assistant" => match m.arr("content").iter().find(|c| c.s("type") == "toolCall") {
            Some(c) => a.tool(c.s("name"), c.at("arguments"), ts),
            None => a.to(if pi_ends(m.s("stopReason")) { Doing::Finished } else { Doing::Unclear }, ts),
        },
        "toolResult" => a.to(Doing::After, ts),
        "user" => a.to(Doing::Unclear, ts),
        _ => {}
    }
}

/// What was read of one conversation file: how much of it, and what it said so far. `dirty`: not on disk yet.
#[derive(serde::Serialize, serde::Deserialize)]
struct Mark { len: u64, pos: u64, skip: bool, a: Activity, #[serde(skip)] touched: i64, #[serde(skip)] dirty: bool }
impl Mark {
    /// A file seen for the first time (or cut shorter): only its tail is read, without the line the cut went through.
    fn tail_of(size: u64, now: i64) -> Mark { let pos = size.saturating_sub(TAIL); Mark { len: 0, pos, skip: pos > 0, a: Activity::default(), touched: now, dirty: false } }
    /// The mark kept on disk for this file, while the file is not shorter than it was read to; else its tail.
    fn load(file: &Path, size: u64, now: i64) -> Mark {
        let kept = crate::store::files::read_json(&saved(file)).filter(|v| v.s("path") == file.to_string_lossy()).and_then(|v| serde_json::from_value::<Mark>(v).ok());
        match kept { Some(m) if m.len <= size && m.pos <= size => Mark { touched: now, ..m }, _ => Mark::tail_of(size, now) }
    }
}
static SEEN: LazyLock<Mutex<HashMap<PathBuf, Mark>>> = LazyLock::new(Default::default);
/// How long a file nobody asks about is remembered.
const FORGET_MS: i64 = 600_000;
/// Where the mark of a conversation file is kept.
fn saved(file: &Path) -> PathBuf { dir().join(format!("{:016x}.json", crate::text::fnv(file.as_os_str().as_encoded_bytes()))) }
fn dir() -> PathBuf { crate::store::files::data_dir().join("activity") }
/// At most this many marks are written at a time, and at most once every `FLUSH_MS`.
const FLUSH_MAX: usize = 64;
const FLUSH_MS: i64 = 30_000;
static FLUSHED: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(i64::MIN);
/// The marks read since the last time, written to disk: copied under the lock, written after it (nothing waits on the
/// disk to read a line). A mark that could not be written stays to write: the first error is returned.
pub fn flush() -> Option<String> {
    let now = crate::clock::now();
    if now.saturating_sub(FLUSHED.load(std::sync::atomic::Ordering::Relaxed)) < FLUSH_MS { return None; }
    FLUSHED.store(now, std::sync::atomic::Ordering::Relaxed);
    let batch: Vec<(PathBuf, Value)> = SEEN.lock().unwrap().iter_mut().filter(|(_, m)| m.dirty).take(FLUSH_MAX).map(|(p, m)| {
        m.dirty = false;
        let mut v = serde_json::to_value(&*m).unwrap_or_default();
        v["path"] = json!(p.to_string_lossy());
        (p.clone(), v)
    }).collect();
    let mut error = None;
    for (p, v) in batch {
        if let Err(e) = crate::store::files::write_json_durable(&saved(&p), &v) {
            if let Some(m) = SEEN.lock().unwrap().get_mut(&p) { m.dirty = true; }
            error.get_or_insert(format!("activity mark not kept: {}", e.msg));
        }
    }
    error
}
/// This process's marks forgotten, as a new process starts (for the tests: a board started again).
pub fn forget() { SEEN.lock().unwrap().clear(); FLUSHED.store(i64::MIN, std::sync::atomic::Ordering::Relaxed); }
/// Marks of files nobody read for a week are dropped.
pub fn prune() {
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(7 * 86400);
    for e in std::fs::read_dir(dir()).into_iter().flatten().flatten() {
        if e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t < old) { let _ = std::fs::remove_file(e.path()); }
    }
}

/// What the program is doing, from its conversation file, handed to `f` as it stands (nothing is copied out of the
/// cache). None: no reader for this program, or no such file.
pub fn activity<R>(kind: &str, file: &Path, f: impl FnOnce(&Activity) -> R) -> Option<R> {
    let step: fn(&mut Activity, &Value) = match kind { "claude" => step_claude, "codex" => step_codex, "pi" => step_pi, _ => return None };
    let size = std::fs::metadata(file).ok()?.len();
    let now = crate::clock::now();
    // A file new to the cache: its mark is read from disk before the lock is taken.
    let new = (!SEEN.lock().unwrap().contains_key(file)).then(|| Mark::load(file, size, now));
    let mut seen = SEEN.lock().unwrap();
    seen.retain(|_, m| now - m.touched < FORGET_MS);
    if let Some(m) = new { seen.entry(file.to_path_buf()).or_insert(m); } // the path is copied once, for a file new to the cache
    let m = seen.get_mut(file)?;
    if size < m.pos { *m = Mark::tail_of(size, now); }
    m.touched = now;
    if size != m.len {
        let mut buf = vec![0u8; (size - m.pos) as usize];
        let read = std::fs::File::open(file).and_then(|mut f| { f.seek(SeekFrom::Start(m.pos))?; f.read_exact(&mut buf) });
        if read.is_err() { seen.remove(file); return None; }
        // Only whole lines count: what follows the last newline waits for the next look.
        if let Some(n) = if m.skip { buf.iter().position(|&b| b == b'\n').map(|i| i + 1) } else { Some(0) } {
            let mut rest = &buf[n..];
            m.skip = false;
            while let Some(i) = rest.iter().position(|&b| b == b'\n') {
                if let Ok(e) = serde_json::from_slice::<Value>(&rest[..i]) { step(&mut m.a, &e); }
                rest = &rest[i + 1..];
            }
            m.pos += (buf.len() - rest.len()) as u64;
        }
        m.len = size;
        m.dirty = true;
    }
    Some(f(&m.a))
}

/// The row's words for what it is doing, only when that is clear: a tool or command it is running, or has just run.
/// None for a question, a finished turn or anything else (the screen then says more).
pub fn line(a: &Activity) -> Option<String> {
    let (tool, d) = (a.tool.to_lowercase(), a.detail.as_str());
    let what = match tool.as_str() {
        _ if !matches!(a.doing, Doing::Tool | Doing::After) => return None,
        "bash" | "exec" | "exec_command" | "shell" | "shell_command" => if d.is_empty() { "Running a command".into() } else { format!("Running `{d}`") },
        "edit" | "multiedit" | "write" | "notebookedit" | "apply_patch" => if d.is_empty() { "Editing files".into() } else { format!("Editing {d}") },
        "read" => if d.is_empty() { "Reading files".into() } else { format!("Reading {d}") },
        "grep" | "glob" => format!("Searching for {d}"),
        "agent" | "task" => format!("Running a subagent: {d}"),
        _ => format!("Using {}", a.tool),
    };
    Some(crate::text::cut(&if a.doing == Doing::After { format!("Done: {what}") } else { what }, 60))
}
