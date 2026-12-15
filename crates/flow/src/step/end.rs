//! The end of a step's turn, in place of the finish line's delivery (`pipeline` hands every task of a step here). It reads
//! the attempt's own result, publishes the declared outputs, and finishes the step with the outcome the agent gave; nothing
//! is committed, synced, checked, pushed, opened, reviewed or merged. No valid result is not an end: the step waits for a person.
use super::{mark, result, settle::settle};
use crate::err::Res;
use crate::exec::finish::{finish, resume, End};
use crate::exec::ids::Ref;
use crate::exec::manifest::publish;
use crate::exec::record::{self, Step, Usage};
use crate::exec::status::{Outcome, Status};
use crate::flow;
use crate::json::*;
use crate::runner::Guard;
use crate::store::tasks::one_line;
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
pub fn end(g: &mut Guard, text: &str) -> Res<()> {
    let t = g.check()?;
    let Some(m) = mark::of(&t) else { return Ok(()) };
    let r: &Ref = &m.at;
    let Some(mut s) = record::step(r)? else { return hold(g, "its step record is gone") };
    if s.claim.as_deref() != Some(&m.claim) { return hold(g, "this row is not the step's current launch"); }
    if s.status.terminal() { return done(g, &s, text); } // a repeat or a late turn end: already settled
    if matches!(s.status, Status::Launching | Status::Unknown) { settle(t.s("id")); s = record::must(r)?; }
    if s.status == Status::NeedsHuman { s = resume(r)?; }
    if s.status != Status::Running { return hold(g, &format!("the step is {:?}, not running: a turn ending is not its result", s.status)); }
    let outcome = match collect(&s, Path::new(t.s("worktree"))) { Ok(o) => o, Err(e) => return hold(g, &format!("No valid result for this attempt: {}", e.msg)) };
    match finish(r, End { status: Status::Completed, outcome: Some(outcome), proof: None, usage: usage(t.s("id")) }) {
        Ok(s) => done(g, &s, text),
        Err(e) => hold(g, &format!("The step could not be finished: {}", e.msg)),
    }
}
