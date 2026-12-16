//! The OS fence of a step's agent, made by the plan's own mount (plan/sandbox.rs). A role that does not write: the unit's
//! worktree, its git folder and the common git folder (refs, objects, config) read-only, except the attempt's own folder.
//! A role that writes: only the policy's protected paths read-only. A fence that cannot be made leaves the step unstarted;
//! a policy that cannot be read fences the whole worktree. A folder outside the tree, or a prompt, is no barrier.
use super::of_row;
use crate::exec::policy::{Policy, Role};
use crate::exec::record::Step;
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
/// The fence of this step under its policy; None where none is asked (a writing role with nothing protected).
pub fn for_role(s: &Step, p: &Policy, role: &Role, tree: &Path) -> Option<Fence> {
    let own = tree.join(result::dir(&s.at()));
    if !role.writes { return Some(whole(tree, vec![own])); }
    let mut guard = vec![];
    for rel in &p.protected {
        // A protected path is the worktree's own, with no link along it: else the whole tree is guarded.
        match std::fs::canonicalize(tree.join(rel)) { Ok(real) if real == tree.join(rel) => guard.push(real), _ => return Some(whole(tree, vec![own])) }
    }
    (!guard.is_empty()).then_some(Fence { guard, open: vec![] })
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
    format!("Step {who}: its role needs the unit's folders read-only for the OS ({}), and none can be made here{}; nothing was started.", tool.name(), tool.why_not(&crate::store::files::data_dir()).map(|w| format!(" ({w})")).unwrap_or_default())
}
