//! The end of a step's turn, in place of the finish line's delivery (`pipeline` hands every task of a step here). It reads
//! the attempt's own result, publishes the declared outputs, and finishes the step with the outcome the agent gave; nothing
//! is committed, synced, checked, pushed, opened, reviewed or merged. No valid result is not an end: the step waits for a person.
use super::{mark, result, settle::settle};
use crate::err::Res;
use crate::exec::finish::{finish, resume, End};
use crate::exec::manifest::publish;
use crate::exec::record::{self, Step, Usage};
use crate::exec::seal;
use crate::policy::gate;
use crate::exec::status::{Outcome, Status};
use crate::flow;
use crate::json::*;
use crate::runner::Guard;
use crate::store::tasks::{one_line, Task};
use std::path::Path;

/// The row waits for a person, with why; the step follows it.
fn hold(g: &mut Guard, why: &str) -> Res<()> {
    let t = g.set(|t| { t.put("stage", "asks"); t.put("kind", "question"); t.put("msg", one_line(why, 2048)); t.put("failure", Value::Null); })?;
    settle(t.s("id"));
    flow::sidebar::tell_sidebar(&t);
    Ok(())
}
/// The row is over, with what the step concluded. Nothing of its place is tidied: the unit's worktree is for the next step.
fn done(g: &mut Guard, s: &Step, text: &str) -> Res<()> {
    let msg = format!("Step {}/{} #{}-{}: {:?}{}", s.run_id, s.step_id, s.iteration, s.attempt, s.status, s.outcome.map(|o| format!(", {o:?}")).unwrap_or_default());
    let t = g.set(|t| { t.put("stage", "done"); t.put("msg", one_line(&msg, 2048)); t.put("summary", text.trim()); t.put("failure", Value::Null); t.put("kind", Value::Null); })?;
    flow::sidebar::tell_sidebar(&t);
    Ok(())
}
/// What the attempt used, from the row's own cumulative count (every conversation of it, subagents and cache included); None
/// when the count is not complete.
fn usage(id: &str) -> Option<Usage> {
    let t = crate::limits::spent::count(id, "agent", 10000)?;
    if t.at("spent").b("partial") { return None; }
    let m = t.at("spent").at("metrics");
    Some(Usage { input_tokens: (m.f("input") + m.f("cacheWrite") + m.f("cacheRead")) as u64, output_tokens: m.f("output") as u64 })
}
/// The attempt's result and every declared output, published once (the same call again is the entry already there).
fn collect(s: &Step, worktree: &Path) -> Res<Outcome> {
    let outcome = result::read(s, worktree)?;
    let rel = result::dir(&s.at());
    for name in &s.spec.outputs { publish(&s.at(), name, worktree, &format!("{rel}/{name}"))?; }
    Ok(outcome)
}
/// What the gate asks before an attempt may be finished: the unit is as its role allows (nothing a read-only role wrote, no protected file
/// or commit changed by a writing one), and what is approved is sealed with the fingerprint of the unit now. Fails closed.
fn guard(s: &Step, outcome: Outcome, worktree: &Path) -> Result<(), String> {
    let (p, role) = crate::policy::of_step(s).map_err(|e| e.msg)?;
    let now = seal::take(worktree, &p.protected, &s.run_id).map_err(|e| e.msg)?;
    let base = seal::baseline_of(&s.at()).map_err(|e| e.msg)?.ok_or("it has no baseline of the unit")?;
    gate::kept(&base, &now, &role)?;
    if outcome == Outcome::Approved { gate::seal(&record::must(&s.at()).map_err(|e| e.msg)?, now).map_err(|e| e.msg)?; }
    Ok(())
}
/// The attempt's end from its own result, for a step that is `running` or waits for a person: the finished step, or why it is
/// not. Nothing of the row changes here.
pub fn complete(t: &Task) -> Result<Step, String> {
    let Some(m) = mark::of(t) else { return Err("not a step's row".into()) };
    let mut s = record::step(&m.at).map_err(|e| e.msg)?.ok_or("its step record is gone")?;
    if s.status == Status::NeedsHuman { s = resume(&m.at).map_err(|e| e.msg)?; }
    if s.status != Status::Running { return Err(format!("the step is {:?}, not running: a turn ending is not its result", s.status)); }
    let tree = Path::new(&s.spec.unit.worktree); // the step's own, not the row's (its agent can write the row)
    let outcome = collect(&s, tree).map_err(|e| format!("No valid result for this attempt: {}", e.msg))?;
    guard(&s, outcome, tree).map_err(|why| format!("The unit is not as this step's role allows: {why}"))?;
    let done = finish(&m.at, End { status: Status::Completed, outcome: Some(outcome), proof: None, usage: usage(t.s("id")) }).map_err(|e| format!("The step could not be finished: {}", e.msg))?;
    super::census::close_own(t); // its own pane, once the step is over and nothing of it runs; never another's
    Ok(done)
}
pub fn end(g: &mut Guard, text: &str) -> Res<()> {
    let t = g.check()?;
    let Some(m) = mark::of(&t) else { return Ok(()) };
    let Some(s) = record::step(&m.at)? else { return hold(g, "its step record is gone") };
    if s.claim.as_deref() != Some(&m.claim) { return hold(g, "this row is not the step's current launch"); }
    if s.status.terminal() { return done(g, &s, text); } // a repeat or a late turn end: already settled
    if matches!(s.status, Status::Launching | Status::Unknown) { settle(t.s("id")); }
    match complete(&t) { Ok(s) => done(g, &s, text), Err(why) => hold(g, &why) }
}
