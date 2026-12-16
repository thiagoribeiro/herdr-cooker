//! Starting a step: the unit's place must be prepared already (a worktree of the repo on the declared branch: nothing is
//! made or renamed here), the launch is claimed first (the contract's claim), then the row is made with its mark and queued
//! as any task is, so admission, slots and the agent's start are the task's own. The step is `launching` until Herdr
//! says the agent is there (settle.rs); a row existing is not that.
use super::mark;
use crate::actions::start::delegate;
use crate::err::Res;
use crate::exec::ids::Ref;
use crate::exec::launch::{claim_launch, Claim};
use crate::exec::record::{self, Step, Unit};
use crate::json::*;
use crate::store::repos::{branch_of, git_out};
use crate::store::tasks::{create_with, Task};
use std::path::Path;

/// What a step's row is told about its own settings: nothing of its place is cleaned, it starts with no plan, and it is
/// neither research nor a conversation (the repo's own settings say nothing of a step).
fn own() -> Vec<(String, Value)> { [("workspace.cleanup", json!(false)), ("research.only", json!(false)), ("chat.only", json!(false)), ("plan.approve", json!("none"))].into_iter().map(|(k, v)| (k.into(), v)).collect() }
pub fn common_dir(dir: &Path) -> Res<std::path::PathBuf> { Ok(std::fs::canonicalize(git_out(dir, &["rev-parse", "--path-format=absolute", "--git-common-dir"])?.trim())?) }
/// The unit's place as declared: a worktree of this repo, not its own checkout, on the declared branch.
pub fn prepared(repo: &Path, u: &Unit) -> Res<()> {
    let wt = Path::new(&u.worktree);
    if !wt.is_dir() { crate::refuse!("unit {}: its worktree {} is not there; it is prepared before a step starts", u.id, u.worktree); }
    if std::fs::canonicalize(wt)? == std::fs::canonicalize(repo)? { crate::refuse!("unit {}: its worktree is the repo's own checkout", u.id); }
    if common_dir(wt)? != common_dir(repo)? { crate::refuse!("unit {}: {} is not a worktree of this repo", u.id, u.worktree); }
    if branch_of(wt) != u.branch { crate::refuse!("unit {}: {} is on `{}`, not on its declared branch `{}`", u.id, u.worktree, branch_of(wt), u.branch); }
    Ok(())
}
/// The row of a launch, made with its mark in the same write (or the one made already: asking again makes no second).
pub fn make_row(repo: &Path, s: &Step, c: &Claim, prompt: &str) -> Res<Task> {
    // A row made before is found by its own mark (its agent has not started: the row is queued only after this returns), and its index is made now if a write failed or was cut off.
    if let Some(t) = mark::row_of(&c.at) { mark::record(t.s("id"), &c.at, &c.token)?; return Ok(t); }
    let mut extra = Obj::new();
    extra.put("step", mark::json(&c.at, &c.token)); extra.put("worktree", s.spec.unit.worktree.clone()); extra.put("branch", s.spec.unit.branch.clone());
    let t = create_with(repo, &format!("{}/{} #{}-{}", s.run_id, s.step_id, s.iteration, s.attempt), prompt, None, extra)?;
    mark::record(t.s("id"), &c.at, &c.token)?; // the row's mark, kept where its agent cannot write
    Ok(t)
}
/// Asks for the row's agent, as for any task, with what its policy asks of this attempt (its agent, its limits: never above the human's).
/// Refused while it is already asked for or at work: that one is not asked twice.
pub fn queue(t: &Task) -> Res<Task> {
    let mut asked = own();
    if let Some(m) = mark::of(t) { asked.extend(crate::policy::launch::settings(t.s("repo"), &record::must(&m.at)?)?); }
    delegate(t.s("id"), asked)
}
/// Claims the launch and queues the agent. Returns the row; the step is `launching` until its agent is seen.
pub fn start(repo: &Path, r: &Ref, prompt: &str) -> Res<Task> {
    let s = record::must(r)?;
    prepared(repo, &s.spec.unit)?;
    crate::policy::launch::prepare(repo, &s)?; // its policy, fence, inputs, unit and tokens: before anything is claimed
    crate::delegate::worktree::exclude_rule_dir(repo); // the step's files under `.herdr-cooker/` are no part of a commit of the unit
    let c = claim_launch(r)?;
    queue(&make_row(repo, &s, &c, prompt)?)
}
