//! While a plan waits for its yes, its writer's program runs where the task's worktree cannot be written: a barrier the
//! program cannot take off, made by this platform's own tool (sandbox/tool.rs: bubblewrap on Linux, `sandbox-exec` on
//! macOS). A write, a chmod, a delete or a commit there is refused. The board starts the program itself in the pane, and
//! herdr finds the agent there (checked on herdr 0.9.3 with bubblewrap 0.9). After the yes the program is ended and
//! started again the usual way. Where no such mount can be made, no plan is written in a repo at all. The plan's reviewer
//! runs in a mount of its own, made the same way, and never inside the writer's: the board starts it from outside.
pub mod inside;
pub mod tool;

use super::lock::git_dir_of;
use super::open;
use crate::herdr::{cli::HerdrError, Herdr};
use crate::json::*;
use crate::store::files::{data_dir, read_obj, write_json};
use crate::store::repos::{cwd_of, is_repo};
use std::path::PathBuf;
use std::sync::Mutex;
pub use tool::Tool;

static KNOWN: Mutex<Option<(Option<Tool>, i64)>> = Mutex::new(None);
/// The tool that makes the read-only mount here, None where none can. `HERDR_COOKER_SANDBOX` says it outright
/// (`bwrap`, `sandbox-exec`, `none`); else this platform's own is tried, and what it found is kept for ten minutes. A
/// try from inside a sandbox is always made afresh and never kept: macOS refuses one sandbox inside another, which says
/// nothing of outside.
pub fn tool() -> Option<Tool> {
    if let Ok(said) = std::env::var("HERDR_COOKER_SANDBOX") { if !said.is_empty() { return if said == "none" { None } else { Some(Tool::of(&said).unwrap_or(Tool::native())) }; } }
    let native = Tool::native();
    if inside::inside() { return native.why_not(&data_dir()).is_none().then_some(native); }
    let now = crate::clock::now();
    if let Some((found, at)) = *KNOWN.lock().unwrap() { if now - at < 600000 { return found; } }
    let file = data_dir().join("sandbox.json");
    let kept = |k: &Obj| k.b("ok").then(|| Tool::of(k.s("tool")).unwrap_or(Tool::native()));
    if let Some(k) = read_obj(&file) { if now - k.i("at") < 600000 { *KNOWN.lock().unwrap() = Some((kept(&k), k.i("at"))); return kept(&k); } }
    let found = native.why_not(&data_dir()).is_none().then_some(native);
    *KNOWN.lock().unwrap() = Some((found, now));
    let _ = write_json(&file, &json!({ "ok": found.is_some(), "tool": native.name(), "at": now }));
    found
}
/// Can a read-only mount be made here?
pub fn sandbox_ok() -> bool { tool().is_some() }
fn q(s: &str) -> String { if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c)) { s.to_string() } else { crate::util::shq(s) } }
/// What the OS keeps a program from writing: `guard` read-only, except `open` (a folder inside a guarded one), and from reading: `hide`
/// (a file that reads as empty: the key of the human's authorizations; a folder `blank` is an empty one: herdr's, with its sockets). The plan's
/// writer and reviewer: the task's own worktree and its git folder. A step's agent: its role's fence (policy/fence.rs).
pub struct Fence { pub guard: Vec<PathBuf>, pub open: Vec<PathBuf>, pub hide: Vec<PathBuf>, pub pin: Vec<PathBuf>, pub blank: Vec<PathBuf> }
impl Fence { pub fn guarding(guard: Vec<PathBuf>) -> Fence { Fence { guard, open: vec![], hide: vec![], pin: vec![], blank: vec![] } } }
/// The folder that may not change: the task's own worktree, or the checkout it works in. None for a folder no repo.
pub fn guarded(t: &Obj) -> Option<PathBuf> { let dir = cwd_of(t); (dir.exists() && is_repo(&dir)).then_some(dir) }
/// Where this task's program runs fenced, if it does: a step's role, or the open plan's worktree, and, once the human has authorized a
/// policy, every agent the board starts: the board's records (and the key) are not its to write or read, so no agent is the human.
pub fn fence(t: &Obj) -> Option<Fence> {
    if crate::step::mark::is(t) { return Some(crate::policy::fence::of(t)); }
    let records = crate::policy::fence::records_of_policies();
    let plan = open(t).then(|| guarded(t)).flatten().map(|tree| {
        let mut guard = vec![tree.clone()];
        guard.extend(git_dir_of(&tree)); // a worktree's git folder is elsewhere; a checkout's is inside it
        Fence::guarding(guard)
    });
    match (plan, records) {
        (Some(mut p), Some(r)) => { p.guard.extend(r.guard); p.hide.extend(r.hide); p.pin.extend(r.pin); p.blank.extend(r.blank); Some(p) }
        (p, r) => p.or(r),
    }
}
/// A program the board runs for itself (a headless helper), in the mount once a policy is authorized: the words to start instead, None
/// where it runs as it always did. Where the mount cannot be made it does not run.
pub fn confined(program: &std::path::Path, args: &[String]) -> Result<Option<(PathBuf, Vec<String>)>, String> {
    let Some(fence) = crate::policy::fence::records_of_policies() else { return Ok(None) };
    let Some(tool) = tool() else { return Err(crate::policy::fence::no_mount("(a helper)")) };
    let mut words = tool.wrap(&fence);
    let first = PathBuf::from(words.remove(0));
    words.push(program.display().to_string());
    words.extend(args.iter().cloned());
    Ok(Some((first, words)))
}
/// Does this task's program run in such a mount?
pub fn boxed(t: &Obj) -> bool { fence(t).is_some() && sandbox_ok() }
/// Why the task cannot start where no mount can be made, naming this platform's tool and who would have run in it
/// (`writer` or `reviewer`).
pub fn no_mount(id: &str, who: &str) -> String { tool().unwrap_or(Tool::native()).no_mount(id, who) }
/// The command that starts a program there. The name it would have had from `agent start` rides along.
pub fn boxed_command(t: &Obj, name: &str, kind: &str, args: &[String]) -> String { command_in(&fence(t).unwrap_or(Fence::guarding(vec![])), name, kind, args) }
fn command_in(fence: &Fence, name: &str, kind: &str, args: &[String]) -> String {
    let tool = tool().unwrap_or(Tool::native());
    let mut all: Vec<String> = vec!["env".into(), format!("HERDR_COOKER_AGENT={name}"), format!("{}=1", inside::MARK)];
    all.extend(tool.wrap(fence));
    all.push(crate::agents::kinds::program(kind).into());
    all.extend(tool.unnested(kind, args));
    all.iter().map(|s| q(s)).collect::<Vec<_>>().join(" ")
}
fn herr(code: &str, msg: String) -> HerdrError { HerdrError { code: code.into(), message: msg } }
/// Start an agent program in a pane: in the read-only mount while the task's plan waits, else as herdr starts one.
/// Answers and fails as `agent start` does: a program whose start-up dialog is in the way is "agent_not_ready". `who`:
/// the plan's `writer` or its `reviewer`, named where it cannot start.
pub fn start_program(api: &Herdr, t: &Obj, name: &str, kind: &str, pane: &str, args: &[String], who: &str) -> Result<(), HerdrError> {
    let fence = fence(t);
    if fence.is_some() && !sandbox_ok() { return Err(herr("failed", if open(t) { no_mount(t.s("id"), who) } else { crate::policy::fence::no_mount(t.s("id")) })); } // never a fenced program in a repo without it
    let Some(fence) = fence else { return api.agent_start(name, kind, pane, args, 60000).map(|_| ()) };
    api.integration_ready(kind)?;
    api.pane_run(pane, &command_in(&fence, name, kind, args))?;
    let step = std::env::var("HERDR_COOKER_READY_STEP_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(250u64);
    let until = crate::clock::now() + 60000;
    loop {
        if let Some(a) = api.agent_get(pane)? {
            if a.s("agent_status") == "blocked" { return Err(herr("agent_not_ready", format!("agent {name} is blocked during startup and is not ready for prompts"))); }
            return api.agent_rename(pane, name).map(|_| ());
        }
        if crate::clock::now() >= until { return Err(herr("failed", tool().unwrap_or(Tool::native()).not_started(kind, t.s("id")))); }
        if step > 0 { std::thread::sleep(std::time::Duration::from_millis(step)); }
    }
}
