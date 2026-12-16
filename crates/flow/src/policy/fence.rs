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
    Fence { guard: [policy::dir(), crate::exec::ids::root()].into_iter().filter_map(real).collect(), open: vec![], hide: real(policy::dir().join(".key")).into_iter().collect(), pin }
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
pub fn for_role(s: &Step, p: &Policy, role: &Role, tree: &Path) -> Option<Fence> {
    let own = tree.join(result::dir(&s.at()));
    if !role.writes { return Some(whole(tree, vec![own])); }
    let mut fence = records();
    for rel in &p.protected {
        // A protected path is the worktree's own, with no link along it: else the whole tree is guarded.
        match std::fs::canonicalize(tree.join(rel)) { Ok(real) if real == tree.join(rel) => fence.guard.push(real), _ => return Some(whole(tree, vec![own])) }
    }
    Some(fence)
}
/// The fence of this step's row; a row whose policy cannot be read has the whole worktree fenced.
pub fn of(t: &Obj) -> Option<Fence> {
    let tree = PathBuf::from(t.s("worktree"));
    let canon = std::fs::canonicalize(&tree).unwrap_or(tree);
    match of_row(t) { Some((s, p, role)) => for_role(&s, &p, &role, &canon), None => Some(whole(&canon, vec![])) }
}
/// What is said where the mount cannot be made; `who` is the step (or its row).
pub fn no_mount(who: &str) -> String {
    let tool = tool().unwrap_or(Tool::native());
    format!("Step {who}: it needs the OS mount that keeps the board's records read-only and its authorizations' key unread ({}), and none can be made here{}; nothing was started. Where policies are not wanted, remove <data>/policy.", tool.name(), tool.why_not(&crate::store::files::data_dir()).map(|w| format!(" ({w})")).unwrap_or_default())
}
