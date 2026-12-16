//! Before a step is claimed, everything its policy asks is checked, so a step that cannot run starts nothing: the policy is
//! authorized and not revoked, the role takes this spec, the agent that attempt would run on can be told to deny the role's
//! tools, the OS mount exists where the role needs it, the inputs and the unit are as the last approval left them, the run has
//! tokens. Then the baseline of the unit is taken and the attempt's folder is made. `settings` is what the row is asked with:
//! the policy's agent for the attempt and its limits, never above what the human set.
use super::{fence, of_step, spend};
use crate::err::{Error, Res};
use crate::exec::policy::{self, lower, Role};
use crate::exec::record::Step;
use crate::exec::seal;
use crate::json::*;
use crate::step::result;
use crate::store::settings::lookup::{lookup, Scope};
use crate::store::settings::places::yours;
use crate::store::settings::values::{agent_of, ms, tokens_of};
use std::path::Path;

fn human(name: &str, repo: &str) -> String { text(&lookup(name, &Scope::repo(repo), &yours()).map(|f| f.value).unwrap_or(Value::Null)) }
/// The agent this attempt runs on, as the policy names it: its list's entry for the attempt (the last one repeats).
pub fn agent_for(role: &Role, attempt: u32) -> Option<&str> { role.agents.get((attempt.max(1) as usize - 1).min(role.agents.len().saturating_sub(1))).map(String::as_str) }
/// The program this attempt would run on: the policy's, else the human's `worker.agent`.
fn kind_of(role: &Role, attempt: u32, repo: &str) -> String { agent_of(&agent_for(role, attempt).map(String::from).unwrap_or_else(|| human("worker.agent", repo))).kind }
/// The settings the row is asked with. A limit the policy sets is the lower of it and the human's own; a human limit stays.
pub fn settings(repo: &str, s: &Step) -> Res<Vec<(String, Value)>> {
    let (_, role) = of_step(s)?;
    let mut out = vec![];
    if let Some(a) = agent_for(&role, s.attempt) { out.push(("worker.agent".to_string(), json!(a))); }
    let none = |n: i64| (n > 0).then_some(n as u64);
    if let Some(n) = lower(role.max_tokens, none(tokens_of(&human("limit.tokens", repo)))) { out.push(("limit.tokens".to_string(), json!(n.to_string()))); }
    if let Some(n) = lower(role.timeout_ms, none(ms(&human("limit.time", repo)))) { out.push(("limit.time".to_string(), json!(format!("{}s", n.div_ceil(1000))))); }
    Ok(out)
}
/// Everything checked before the claim; the baseline taken and the attempt's folder made (the same again changes nothing).
pub fn prepare(repo: &Path, s: &Step) -> Res<()> {
    let hash = crate::exec::record::run(&s.run_id)?.map(|r| r.refs.policy_hash).unwrap_or_default();
    let p = policy::launchable(&hash)?;
    let role = p.role(&s.spec.role)?;
    p.check_spec(&s.spec)?;
    let name = crate::store::repos::repo_of(repo)?.0;
    let denied = role.tools.denied();
    if !denied.is_empty() { crate::agents::tools::deny_args(&kind_of(role, s.attempt, &name), &denied).map_err(Error::refused)?; }
    if fence::needed(&p, role) && !crate::plan::sandbox::sandbox_ok() { crate::refuse!("step {}/{}: its role needs the unit's folders read-only for the OS, and no mount can be made here (bubblewrap or sandbox-exec): nothing was started", s.run_id, s.step_id); }
    let tree = Path::new(&s.spec.unit.worktree);
    let now = crate::policy::gate::ready(s, &p).map_err(Error::refused)?;
    spend::check(&s.run_id, p.max_tokens).map_err(Error::refused)?;
    seal::baseline(&s.at(), || Ok(now))?;
    std::fs::create_dir_all(tree.join(result::dir(&s.at())))?;
    Ok(())
}
/// The arguments that tell this row's program to deny its role's tools (none for a row that is no step's). A step whose policy
/// cannot be read, or whose program cannot be told, is not started.
pub fn tools(t: &Obj, kind: &str) -> Res<Vec<String>> {
    if !crate::step::mark::is(t) { return Ok(vec![]); }
    let Some((_, _, role)) = super::of_row(t) else { crate::refuse!("the policy of this step cannot be read: it is not started") };
    let denied = role.tools.denied();
    if denied.is_empty() { return Ok(vec![]); }
    crate::agents::tools::deny_args(kind, &denied).map_err(Error::refused)
}
/// The time an attempt may take: the role's, lowered by what was asked (`--timeout`), never raised by it.
pub fn timeout(r: &crate::exec::ids::Ref, asked: Option<u64>) -> Res<Option<u64>> {
    let (_, role) = of_step(&crate::exec::record::must(r)?)?;
    Ok(lower(role.timeout_ms, asked))
}
