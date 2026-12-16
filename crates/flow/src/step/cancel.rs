//! Cancelling a step with proof. The cancel is asked for first, durably (`request_cancel`): from then on no row is made, asked
//! for or started for the step (`launch::may_start`, inside each of those compare-and-sets), so what is found afterwards can only
//! shrink. The row is stopped by the task's own stop, then the work is looked at (census.rs) until it is at rest, and only
//! a clear, repeated reading is a proof: its job gone by identity, no agent of its pane at work, nothing tied to it running,
//! nothing running from or holding a file in its folders, its transcript still. Anything else leaves the cancel `unknown`: the
//! unit and the steps after it stay blocked, and what a person must end is named. Asking again reads again.
use super::{census, mark};
use crate::err::Res;
use crate::exec::cancel::{cancel_unknown, confirm_cancel, confirm_timeout, request_cancel};
use crate::exec::ids::Ref;
use crate::exec::record::{self, Step};
use crate::exec::status::{Cancel, Proof, ProofKind, Status};
use crate::json::*;
use crate::store::procid::{life, Life};
use crate::store::tasks::{get, Task};

/// How a step stands after it was settled, and what a person has to end when its cancel is not confirmed.
pub struct Settled { pub step: Step, pub needs: Vec<String> }
/// Why the work is stopped: a person asked (`cancelled`) or its time ran out (`timed_out`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Cause { Asked, TimeOut }
const WAIT_MS: i64 = 4000;
fn transcript(t: &Task) -> Option<(u64, i64)> {
    let f = crate::agents::adapter::transcript(t.s("agent"), t.s("session"), &crate::store::repos::cwd_of(t)).filter(|_| t.b("session"))?;
    let m = std::fs::metadata(f).ok()?;
    Some((m.len(), m.modified().ok().and_then(|x| x.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64).unwrap_or(0)))
}
/// The census, repeated until it is clear or the time is up (an interrupted agent takes a moment to be at rest): ending what is tied again each time.
fn at_rest(row: &Task) -> Result<census::Census, Vec<String>> {
    let until = crate::clock::now() + WAIT_MS;
    loop {
        let c = census::scan(row);
        if c.clear() { return Ok(c); }
        if crate::clock::now() >= until { return Err(c.tied.iter().map(|(p, _)| crate::herdr::busy::found(*p as i64) + ", tied to it, still runs").chain(c.strays).chain(c.gaps).collect()); }
        if !c.tied.is_empty() { census::end_tied(row); }
        crate::clock::pause(200);
    }
}
/// The proof that the relevant work of a launched step ended, or what is not proved.
fn stop_work(row: &Task) -> Result<Proof, Vec<String>> {
    let id = row.t("id");
    let _ = crate::actions::talk::stop_as(&id, true); // a row at rest already (it failed, it waits) says so: the census decides
    if let Some(t) = get(&id) { crate::actions::talk::kill_runner(&t); } // a job of a row with no pane yet is not ended by the stop alone
    let until = crate::clock::now() + WAIT_MS;
    loop {
        let t = get(&id).ok_or_else(|| vec!["its row is gone".to_string()])?;
        match life(t.at("runner")) { Life::Gone => break, Life::Alive if crate::clock::now() < until => crate::clock::pause(100), l => return Err(vec![format!("its job (pid {}) is {l:?}: its effects are not known to have ended", t.at("runner").i("pid"))]) }
    }
    let row = get(&id).ok_or_else(|| vec!["its row is gone".to_string()])?;
    let c = at_rest(&row)?;
    let seen = transcript(&row);
    crate::clock::pause(1000); // a quiet window: a writer that is still there shows in the second reading
    let again = at_rest(&row)?;
    if transcript(&row) != seen { return Err(vec!["its transcript grew while it was stopped".into()]); }
    Ok(Proof::new(ProofKind::CancelConfirmed, &format!("herdr: its job is gone; pane(s) {} hold no agent at work; nothing tied to its token or its tree, nor from or holding a file in its folders, runs; transcript {}; the agent stays at rest in its pane and may be resumed ({} readings)", c.panes.join(", "), if seen.is_some() { "unchanged over a quiet window" } else { "not found, nothing to read" }, if again.clear() { 2 } else { 1 })))
}
/// What proves a step that was never asked to run, from its record and its row.
fn never(row: Option<&Task>, s: &Step) -> Option<Proof> {
    let said = match row { None if matches!(s.status, Status::Planned | Status::Launching) => "no row of its launch exists, and none can be made after its cancel", Some(t) if t.s("stage") == "todo" => "its row was never asked for, and cannot be after its cancel", _ => return None };
    Some(Proof::new(ProofKind::NeverStarted, said))
}
/// Asks for the cancel and settles it: `cancelled` (or `timed_out`) with its proof, or the cancel still open (`unknown`) with what a
/// person must end.
pub fn cancel(r: &Ref, why: Cause) -> Res<Settled> {
    let s = record::must(r)?;
    if s.status.terminal() { return Ok(Settled { step: s, needs: vec![] }); }
    request_cancel(r)?;
    let row = mark::row_of(r).filter(|t| mark::of(t).is_some_and(|m| s.claim.as_deref() == Some(&m.claim)));
    let proof = match never(row.as_ref(), &s) { Some(p) => Ok(p), None => row.as_ref().ok_or_else(|| vec!["its row is not found".to_string()]).and_then(stop_work) };
    match proof {
        Ok(p) => Ok(Settled { step: if why == Cause::Asked { confirm_cancel(r, p)? } else { confirm_timeout(r, p)? }, needs: vec![] }),
        Err(needs) => { let step = record::must(r)?; Ok(Settled { step: if step.cancel == Cancel::Requested { cancel_unknown(r)? } else { step }, needs }) }
    }
}
