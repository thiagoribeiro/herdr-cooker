//! Keeping a step's record and its row in step: the one table from the row's stage to the step's status, applied after
//! every job of the row and every hook reading. A step runs when Herdr shows its agent; it waits for a person whenever its
//! row does (a question, a failure, a stop); it never ends here (that is `end`, with a result) and a failure never stays `running`.
use super::{evidence, mark};
use crate::err::Res;
use crate::exec::finish::{finish, resume, End};
use crate::exec::launch::{reconcile as settle_with, Evidence};
use crate::exec::record;
use crate::exec::status::{Cancel, Status};
use crate::json::*;
use crate::store::tasks::{get, one_line, update_wait, Change, Task};

/// The row waits for a person, or has stopped without a result.
pub fn waiting(t: &Task) -> bool { ["asks", "nosummary", "failed", "stopped"].contains(&t.s("stage")) }
/// Row to record, once; errors leave both as they are (the next job or reading tries again).
pub fn settle(id: &str) { let _ = apply(id); }
fn apply(id: &str) -> Res<()> {
    let Some(t) = get(id) else { return Ok(()) };
    let Some(m) = mark::of(&t) else { return Ok(()) };
    let Some(mut s) = record::step(&m.at)? else { return Ok(()) };
    if s.claim.as_deref() != Some(&m.claim) { return Ok(()); } // the row of another launch: nothing of this record's
    if matches!(s.status, Status::Launching | Status::Unknown) {
        match evidence::of(&t, s.status) { Evidence::Nothing => {} ev => s = settle_with(&m.at, ev)? }
    }
    // A person marked the row done: that is no result. The step ends if its own result is there; else the row is not done.
    if t.s("stage") == "done" && !s.status.terminal() {
        if let Err(why) = super::end::complete(&t) {
            update_wait(id, 10000, |t| { if t.s("stage") != "done" { return Ok(Change::Keep); } t.put("stage", "asks"); t.put("kind", "question"); t.put("msg", one_line(&format!("Marked done, but {why}"), 2048)); Ok(Change::Write) })?;
        }
        return apply(id);
    }
    match (s.status, waiting(&t)) {
        (Status::Running, true) => { finish(&m.at, End { status: Status::NeedsHuman, outcome: None, proof: None, usage: None })?; }
        (Status::NeedsHuman, false) if t.s("stage") != "done" && s.cancel == Cancel::None => { resume(&m.at)?; } // a cancel open: never brought back
        _ => {}
    }
    Ok(())
}
/// Recovery: what is found out about a step that is `launching`, `running` or `unknown`, taken by the contract's `reconcile`
/// (without evidence it is `unknown`, never launched again). A row that was made and not queued is queued; one already asked
/// for is left to its own job (a start whose runner was lost is retried by the hook).
pub fn reconcile(r: &crate::exec::ids::Ref) -> Res<record::Step> {
    let s = record::must(r)?;
    if !matches!(s.status, Status::Launching | Status::Running | Status::Unknown) { return Ok(s); }
    let row = mark::row_for(r, &s);
    let Some(t) = row else { return settle_with(r, Evidence::Nothing).or_else(|e| ended_meanwhile(r, &s, e)) };
    let t = super::window::adopt(&t).unwrap_or(t); // a pane it made and could not save its link for is found by its token
    if t.s("stage") == "todo" { let _ = super::start::queue(&t); }
    let t = get(t.s("id")).unwrap_or(t);
    match evidence::of(&t, s.status) { Evidence::Nothing if evidence::starting(&t) => {} ev => { if let Err(e) = settle_with(r, ev) { ended_meanwhile(r, &s, e)?; } } } // its own start is on its way: not found, not lost
    apply(t.s("id"))?;
    record::must(r)
}
/// What `reconcile` found out was not its to do: the step ended by its own result while it looked (a person's `finish`, the agent's
/// hook), which is the answer, not an error.
fn ended_meanwhile(r: &crate::exec::ids::Ref, was: &record::Step, e: crate::err::Error) -> Res<record::Step> {
    match record::must(r) { Ok(now) if now.status != was.status && now.status.terminal() => Ok(now), _ => Err(e) }
}
