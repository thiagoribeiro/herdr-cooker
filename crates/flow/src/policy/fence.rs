//! The OS fence of a step's agent, made by the plan's own mount (plan/sandbox.rs). A role that does not write: the unit's
//! worktree, its git folder and the common git folder (refs, objects, config) read-only, except the attempt's own folder.
//! A role that writes: only the policy's protected paths read-only. A fence that cannot be made leaves the step unstarted;
//! a policy that cannot be read fences the whole worktree. A folder outside the tree, or a prompt, is no barrier.
use super::of_row;
use crate::json::*;
use crate::plan::{lock::git_dir_of, sandbox::{tool, Fence, Tool}};
use crate::step::{result, start::common_dir};
use std::path::{Path, PathBuf};

fn whole(tree: &Path, open: Vec<PathBuf>) -> Fence {
    let mut guard = vec![tree.to_path_buf()];
    guard.extend(git_dir_of(tree));
    guard.extend(common_dir(tree));
    Fence { guard, open }
}
/// The fence of this step's row; None where none is asked (a writing role with nothing protected).
pub fn of(t: &Obj) -> Option<Fence> {
    let tree = PathBuf::from(t.s("worktree"));
    let canon = std::fs::canonicalize(&tree).unwrap_or(tree);
    let Some((s, p, role)) = of_row(t) else { return Some(whole(&canon, vec![])) };
    if !role.writes { return Some(whole(&canon, vec![canon.join(result::dir(&s.at()))])); }
    let mut guard = vec![];
    for rel in &p.protected {
        // A protected path is the worktree's own, with no link along it: else the whole tree is guarded.
        match std::fs::canonicalize(canon.join(rel)) { Ok(real) if real == canon.join(rel) => guard.push(real), _ => return Some(whole(&canon, vec![canon.join(result::dir(&s.at()))])) }
    }
    (!guard.is_empty()).then_some(Fence { guard, open: vec![] })
}
/// Does this role need the mount at all?
pub fn needed(p: &crate::exec::policy::Policy, role: &crate::exec::policy::Role) -> bool { !role.writes || !p.protected.is_empty() }
/// What is said where the mount cannot be made.
pub fn no_mount(t: &Obj) -> String {
    let tool = tool().unwrap_or(Tool::native());
    format!("Step {}: its role needs the unit's folders read-only for the OS ({}), and none can be made here{}. Nothing was started.", t.s("id"), tool.name(), tool.why_not(&crate::store::files::data_dir()).map(|w| format!(" ({w})")).unwrap_or_default())
}
