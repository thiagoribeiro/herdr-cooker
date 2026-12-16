//! A job asked for from inside the board's own sandbox (plan/sandbox/inside.rs), such as the finish runner a plan
//! writer's turn-end hook starts: a runner started there would run in that sandbox too, unable to make the worktree
//! writable again or to start the plan's reviewer in a mount of its own (macOS allows no sandbox inside another). So it
//! is written down in the data folder instead, and the next housekeeping pass outside starts it: the keeper's (every
//! second or two), or any herdr hook's. A command typed in a shell or run by a script does the same while a keeper runs
//! on this machine: the command may end, and everything it started with it (a systemd oneshot ends its whole cgroup,
//! #312), while the keeper's own runners live on.
use crate::json::*;
use crate::plan::sandbox::inside::boxed;
use crate::store::files::{data_dir, read_obj, write_json};
use std::cell::Cell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

thread_local! { static BY_COMMAND: Cell<bool> = const { Cell::new(false) }; }
/// While it is held, this is a command's (cli/mod.rs): the jobs it asks for go to the keeper when one runs.
pub struct ByCommand;
pub fn by_command() -> ByCommand { BY_COMMAND.with(|b| b.set(true)); ByCommand }
impl Drop for ByCommand { fn drop(&mut self) { BY_COMMAND.with(|b| b.set(false)); } }
/// A job asked for now is handed to the keeper: a command's, with a keeper alive on this machine.
pub fn hands_over() -> bool { BY_COMMAND.with(|b| b.get()) && crate::keeper::keeper_alive() }
fn folder() -> PathBuf { data_dir().join("asked-jobs") }
/// Where a step's agent asks: its mount holds `asked-jobs` read-only and this folder alone writable, and the board starts what is written here only for a
/// step's own row (never a task the agent made or one of the person's), so what it asks cannot start an agent that is not in the mount.
pub fn step_folder() -> PathBuf { let d = folder().join("step"); let _ = std::fs::create_dir_all(&d); d }
static N: AtomicUsize = AtomicUsize::new(0);
/// The job, written down for outside. Returns 0: nothing was started here.
pub fn ask(job: &str, id: &str, extra: &[&str]) -> u32 {
    let name = format!("{}-{}-{}.json", crate::clock::now(), std::process::id(), N.fetch_add(1, Ordering::SeqCst));
    let ask = json!({ "job": job, "id": id, "extra": extra, "at": crate::clock::now() });
    if write_json(&folder().join(&name), &ask).is_err() { let _ = write_json(&step_folder().join(name), &ask); } // read-only here: a step's mount
    0
}
/// The files asked, oldest first, each with whether it was written by a step's agent.
fn files() -> Vec<(PathBuf, bool)> {
    let of = |d: PathBuf, step: bool| -> Vec<(PathBuf, bool)> { std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).map(|p| (p, step)).collect() };
    let mut v = of(folder(), false);
    v.extend(of(folder().join("step"), true));
    v.sort();
    v
}
fn job_of(o: &Obj) -> (String, String, Vec<String>) { (o.t("job"), o.t("id"), strings(o.at("extra"))) }
/// The jobs asked for and not started yet, oldest first: (job, task, extra).
pub fn asked() -> Vec<(String, String, Vec<String>)> { files().iter().filter_map(|(f, _)| read_obj(f)).map(|o| job_of(&o)).collect() }
/// Start each one, once: whoever takes its file off starts it. Nothing is started from inside the mount, nor by a
/// command that hands its jobs over.
pub fn start_asked() {
    if boxed() || hands_over() { return; }
    let mut done: Vec<(String, String, Vec<String>)> = vec![];
    for (f, by_step) in files() {
        let Some(o) = read_obj(&f) else { continue };
        if std::fs::remove_file(&f).is_err() { continue; } // another pass took it
        let job = job_of(&o);
        if job.0.is_empty() || job.1.is_empty() || done.contains(&job) { continue; }
        if by_step && !crate::store::tasks::get(&job.1).is_some_and(|t| crate::step::mark::is(&t)) { continue; } // an agent in the mount starts nothing that is not a step's own
        let extra: Vec<&str> = job.2.iter().map(|s| s.as_str()).collect();
        // A sync is started only when no runner has its task, as the pass would start it here (#401).
        if job.0 == "sync" { super::spawn_claimed(&job.0, &job.1, &extra); } else { super::spawn_runner(&job.0, &job.1, &extra); }
        done.push(job);
    }
}
