//! The OS fence of a step's agent, made by the plan's own mount (plan/sandbox.rs). A role that does not write: the unit's
//! worktree, its git folder and the common git folder (refs, objects, config) read-only, except the attempt's own folder.
//! A role that writes: only the policy's protected paths read-only. Every agent the board starts, once the human has authorized a policy,
//! has the board's records (the human's authorizations, the runs' baselines and approvals) read-only and the authorizations' key unread. A fence that cannot be made leaves the step unstarted;
//! a policy that cannot be read fences the whole worktree. A folder outside the tree, or a prompt, is no barrier.
use super::of_row;
use crate::exec::policy::{self, Policy, Role};
use crate::exec::record::Step;
use crate::json::*;
use crate::plan::{lock::git_dir_of, sandbox::{tool, Fence, Tool}};
use crate::step::{result, start::common_dir};
use std::path::{Path, PathBuf};

/// The board's own records, read-only for every agent it starts: the human's authorizations and the runs' records (each attempt's
/// baseline and approval); the key of the authorizations reads as empty. So no agent makes or edits what a gate relies on, or seals a record.
fn records() -> Fence {
    let real = |d: PathBuf| std::fs::canonicalize(&d).ok();
    // The folders that hold them are pinned (each a mount of its own, up to the root): renaming one, to put another where it was, is refused.
    let pin = real(crate::store::files::data_dir()).map(|d| { let mut up: Vec<PathBuf> = d.ancestors().filter(|a| *a != Path::new("/") && !a.as_os_str().is_empty()).map(Path::to_path_buf).collect(); up.reverse(); up }).unwrap_or_default();
    // The shared budget ledger is what the run's token cap and its unknown usage are read from. Its file is mounted as it is (the board, outside,
    // writes it by replacing it, which this view does not follow: nothing in the mount reads the budget).
    let guard = [policy::dir(), crate::exec::ids::root(), crate::store::files::data_dir().join("budget-ledger.json")].into_iter().filter_map(real).collect();
    // The ways out the user's own session offers to a program in the mount, which would run what it is asked outside it (`systemd-run --user`):
    // its bus and its manager's private socket read as an empty file.
    let mut hide: Vec<PathBuf> = [policy::dir().join(".key")].into_iter().chain(session_sockets()).filter_map(real).collect();
    hide.dedup();
    Fence { guard, open: vec![], hide, pin }
}
/// The sockets of the user's session manager: the bus (where `DBUS_SESSION_BUS_ADDRESS` or the runtime folder say) and systemd's private one.
fn session_sockets() -> Vec<PathBuf> {
    let run = std::env::var("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(format!("/run/user/{}", unsafe { libc::getuid() })));
    let said = std::env::var("DBUS_SESSION_BUS_ADDRESS").ok().and_then(|a| a.strip_prefix("unix:path=").map(|p| PathBuf::from(p.split(',').next().unwrap_or(p))));
    [run.join("bus"), run.join("systemd/private")].into_iter().chain(said).collect()
}
/// The records' fence for an agent that is no step's, once the human has authorized a policy (the key exists); None before.
pub fn records_of_policies() -> Option<Fence> { policy::dir().join(".key").exists().then(records) }
fn whole(tree: &Path, open: Vec<PathBuf>) -> Fence {
    let mut f = records();
    f.guard.extend([tree.to_path_buf()].into_iter().chain(git_dir_of(tree)).chain(common_dir(tree)));
    f.open = open;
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
    let tree = PathBuf::from(t.s("worktree"));
    let canon = std::fs::canonicalize(&tree).unwrap_or(tree);
    match of_row(t) { Some((s, p, role)) => for_role(&s, &p, &role, &canon), None => whole(&canon, vec![]) }
}
/// What is said where the mount cannot be made; `who` is the step (or its row).
pub fn no_mount(who: &str) -> String {
    let tool = tool().unwrap_or(Tool::native());
    format!("Step {who}: it needs the OS mount that keeps the board's records read-only and its authorizations' key unread ({}), and none can be made here{}; nothing was started. Where policies are not wanted, remove <data>/policy.", tool.name(), tool.why_not(&crate::store::files::data_dir()).map(|w| format!(" ({w})")).unwrap_or_default())
}
