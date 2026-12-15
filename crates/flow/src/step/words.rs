//! What a step's agent is told in place of the task's own rules about its worktree: where it works, that nothing is
//! delivered by the board, and where its result and outputs go.
use super::result::dir;
use super::mark;
use crate::exec::record;
use crate::json::*;

pub fn words(t: &Obj) -> String {
    let Some(m) = mark::of(t) else { return String::new() };
    let Ok(Some(s)) = record::step(&m.at) else { return String::new() };
    let (d, outs) = (dir(&m.at), s.spec.outputs.join(", "));
    format!("You are in the worktree of a unit of work, on branch {}; it is shared by the steps of this run and stays as it is. This is step {} of run {} (role {}, iteration {}, attempt {}); the board delivers nothing of it: do not commit, push, open a pull request, merge or switch branches. \
        When you are done, write in {d}/ (under your worktree) the declared outputs ({}) and result.json: {{\"schema_version\":1,\"run_id\":\"{}\",\"step_id\":\"{}\",\"iteration\":{},\"attempt\":{},\"identity_hash\":\"{}\",\"outcome\":\"approved\"|\"changes_required\"|\"inconclusive\"}} (exactly these fields). \
        The outcome says what you concluded; finishing is not approving. A result of another attempt, or a missing or malformed one, stops this step for a person.",
        t.s("branch"), s.step_id, s.run_id, s.spec.role, s.iteration, s.attempt, if outs.is_empty() { "none".into() } else { outs }, s.run_id, s.step_id, s.iteration, s.attempt, s.identity_hash)
}
