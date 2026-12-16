//! The OS fence of a step's agent, made by the plan's own mount (plan/sandbox.rs). A role that does not write: the unit's
//! worktree, its git folder and the common git folder (refs, objects, config) read-only, except the attempt's own folder.
//! A role that writes: only the policy's protected paths read-only. Every step's agent has the board's records (the human's authorizations, the runs'
//! baselines and approvals, the ledger) read-only and the authorizations' key unread; no other agent is fenced. A fence that cannot be made leaves the step unstarted;
//! a policy that cannot be read fences the whole worktree. A folder outside the tree, or a prompt, is no barrier.
use super::of_row;
use crate::exec::policy::{self, Policy, Role};
use crate::exec::record::Step;
use crate::json::*;
use crate::plan::{lock::git_dir_of, sandbox::{tool, Fence, Tool}};
use crate::step::{result, start::common_dir};
use std::path::{Path, PathBuf};

/// The board's own records, read-only for a step's agent: the human's authorizations and the runs' records (each attempt's
/// baseline and approval); the key of the authorizations reads as empty. So no step's agent makes or edits what a gate relies on, or seals a record.
fn records() -> Fence {
    let real = |d: PathBuf| std::fs::canonicalize(&d).ok();
    // The folders that hold them are pinned (each a mount of its own, up to the root): renaming one, to put another where it was, is refused.
    let pin = real(crate::store::files::data_dir()).map(|d| { let mut up: Vec<PathBuf> = d.ancestors().filter(|a| *a != Path::new("/") && !a.as_os_str().is_empty()).map(Path::to_path_buf).collect(); up.reverse(); up }).unwrap_or_default();
    // The board's whole home is read-only: its records and ledger, but also all the keeper or a pass reads and acts on (tasks, queue, automations, settings,
    // mandates), or what an agent wrote there would be started outside the mount, with any prompt. A folder is guarded whole, so what the board adds to it later is too.
    // Open: what a step itself writes (its row's folder and reports, see `of`), the locks every command takes, and the one folder the board reads for a step's own row.
    let queue = crate::runner::outside::step_folder(); // made first: a folder that is not there cannot be bound
    let guard = [crate::store::files::home_dir(), crate::store::files::data_dir(), crate::store::files::config_dir(), crate::store::files::reports_dir()].into_iter().filter_map(real).fold(vec![], |mut v: Vec<PathBuf>, p| { if !v.contains(&p) { v.push(p); } v });
    let open = [queue, crate::store::files::data_dir().join("locks")].into_iter().filter_map(real).collect();
    // Ways to have something run outside the mount, for a program that can reach them: herdr's control sockets (a pane), the session manager and the container
    // services of the user's session (`systemd-run --user`, a container with the disk mounted in it). A socket reads as an empty file; a folder of them as an empty one,
    // so the sockets made in it later (a named herdr session) are out of reach too. What a hook of an agent tells herdr is told by the board, from outside.
    let (herdr, told) = crate::herdr::cli::control_places();
    let (files, dirs) = brokers();
    let hide: Vec<PathBuf> = std::iter::once(policy::dir().join(".key")).chain(told).chain(files).filter_map(real).fold(vec![], |mut v, p| { if !v.contains(&p) { v.push(p); } v });
    let blank = std::iter::once(herdr).chain(dirs).filter_map(real).collect();
    Fence { guard, open, hide, pin, blank, pids: false }
}
/// What the user's account offers to have a program started outside a mount, as it stands here: (sockets, folders of them). Only what exists is named.
/// Not named, and not reached by this: a program started by the user's login (ssh to this machine with a key or the agent, `at`, a cron job).
fn brokers() -> (Vec<PathBuf>, Vec<PathBuf>) {
    let run = std::env::var("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(format!("/run/user/{}", unsafe { libc::getuid() })));
    let said = std::env::var("DBUS_SESSION_BUS_ADDRESS").ok().and_then(|a| a.strip_prefix("unix:path=").map(|p| PathBuf::from(p.split(',').next().unwrap_or(p))));
    let all = [run.join("bus"), run.join("systemd"), run.join("podman"), run.join("varlink"), run.join("docker.sock"), run.join("docker"), "/run/docker.sock".into(), "/var/run/docker.sock".into(), "/run/podman".into(), "/run/containerd".into()];
    let (dirs, files): (Vec<PathBuf>, Vec<PathBuf>) = all.into_iter().chain(said).filter(|p| p.exists()).partition(|p| p.is_dir());
    (files, dirs)
}
fn whole(tree: &Path, open: Vec<PathBuf>) -> Fence {
    let mut f = records();
    f.guard.extend([tree.to_path_buf()].into_iter().chain(git_dir_of(tree)).chain(common_dir(tree)));
    f.open.extend(open);
    f
}
/// The fence of a deterministic check of a workflow: the code it runs is the worktree's, written by a step's agent, so it runs where that
/// agent's own program runs: the board's records and home read-only, herdr and the brokers out of reach, the protected paths read-only,
/// the tree and its build folders writable, in a process namespace that dies with its supervisor.
pub fn check(p: &Policy, tree: &Path) -> Fence {
    let mut f = records();
    for rel in &p.protected {
        match std::fs::canonicalize(tree.join(rel)) { Ok(real) if real == tree.join(rel) => f.guard.push(real), _ => { f.guard.push(tree.to_path_buf()); } }
    }
    f.pids = true;
    f
}
/// The fence of this step under its policy: every step has one (the board's records at least).
pub fn for_role(s: &Step, p: &Policy, role: &Role, tree: &Path) -> Fence {
    let own = tree.join(result::dir(&s.at()));
    if !role.writes { return whole(tree, vec![own]); }
    let mut fence = records();
    for rel in &p.protected {
        // A protected path is the worktree's own, with no link along it: else the whole tree is guarded.
        match std::fs::canonicalize(tree.join(rel)) { Ok(real) if real == tree.join(rel) => fence.guard.push(real), _ => return whole(tree, vec![own]) }
    }
    fence
}
/// The fence of this step's row; a row whose policy cannot be read has the whole worktree fenced.
pub fn of(t: &Obj) -> Fence {
    let canon = |w: &str| std::fs::canonicalize(w).unwrap_or_else(|_| PathBuf::from(w));
    // The step's worktree is its record's: the row says it too, but its agent can write the row.
    let mut f = match of_row(t) { Some((s, p, role)) => for_role(&s, &p, &role, &canon(&s.spec.unit.worktree)), None => whole(&canon(t.s("worktree")), vec![]) };
    // its own row's folder (its state, its closing note) and its reports
    f.open.extend([crate::store::files::dir_of(t.s("id")), crate::store::files::reports_dir().join(t.s("id"))].into_iter().filter_map(|d| { let _ = std::fs::create_dir_all(&d); std::fs::canonicalize(d).ok() }));
    f

}
/// What is said where the mount cannot be made; `who` is the step (or its row).
pub fn no_mount(who: &str) -> String {
    let tool = tool().unwrap_or(Tool::native());
    format!("Step {who}: it needs the OS mount that keeps the board's records read-only and its authorizations' key unread ({}), and none can be made here{}; nothing was started. Where policies are not wanted, remove <data>/policy.", tool.name(), tool.why_not(&crate::store::files::data_dir()).map(|w| format!(" ({w})")).unwrap_or_default())
}
