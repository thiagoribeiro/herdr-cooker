//! Cancelling an execution as three separate facts: it was asked for, it is confirmed (with proof that the work stopped),
//! or nobody can tell. Only a confirmation ends the execution as `cancelled`; the other two hold its unit and its
//! successors. The contract records; stopping the work is the executor's.
use super::ids::{lock, run_dir, Ref};
use super::record::{self, Step};
use super::status::{Cancel, Proof, ProofKind, Status};
use crate::err::Res;
use crate::store::files::with_lock;

/// The run's own stop, written before an engine is asked to stop anything: from then on no step of the run is made, claimed or
/// started (`begin_step`, `launch::may_start`), also a step that has no record yet. Durable; asked again, it stays.
pub fn request_run_cancel(run: &str) -> Res<()> {
    super::ids::check("run id", run)?;
    with_lock(&lock(run), || {
        let f = run_dir(run).join("cancel.json");
        if f.try_exists()? { return Ok(()); }
        super::record::write(&f, &serde_json::json!({ "schema_version": super::record::SCHEMA, "requested_at": crate::clock::now() }))
    })
}
/// Is a stop of the whole run asked for? A file that cannot be told is "yes": nothing starts on a doubt.
pub fn run_cancelled(run: &str) -> bool { run_dir(run).join("cancel.json").try_exists().unwrap_or(true) }

/// A cancel is asked for. Asked again, it is still asked for.
pub fn request_cancel(r: &Ref) -> Res<Step> {
    record::update(r, |s| {
        if s.status.terminal() { crate::refuse!("{}/{} is already {:?}", r.key.run, r.key.step, s.status); }
        if s.cancel == Cancel::None { s.cancel = Cancel::Requested; s.touch(); }
        Ok(())
    }).map(|(s, ())| s)
}
/// The cancel is confirmed with proof that the work stopped (`CancelConfirmed`, `SessionGone`, or `NeverStarted` for a step
/// that was never launched). Only after `request_cancel`; a `launching` step is cancelled too, with its proof.
pub fn confirm_cancel(r: &Ref, p: Proof) -> Res<Step> { end_open_cancel(r, p, Status::Cancelled) }
/// The time ran out, the work was stopped and the proof is here: the attempt is `timed_out` (not `cancelled`), its cancel settled.
pub fn confirm_timeout(r: &Ref, p: Proof) -> Res<Step> { end_open_cancel(r, p, Status::TimedOut) }
fn end_open_cancel(r: &Ref, p: Proof, to: Status) -> Res<Step> {
    record::update(r, |s| {
        if !matches!(s.cancel, Cancel::Requested | Cancel::Unknown) { crate::refuse!("{}/{} has no cancel open: ask for one first", r.key.run, r.key.step); }
        if !matches!(p.kind, ProofKind::CancelConfirmed | ProofKind::SessionGone | ProofKind::NeverStarted) { crate::refuse!("a {:?} proof does not confirm a cancel", p.kind); }
        s.prove(p, to)?; s.go(to)?; s.cancel = Cancel::Confirmed;
        Ok(())
    }).map(|(s, ())| s)
}
/// The executor could not tell whether the work stopped. It blocks like a cancel that is asked for, until confirmed.
pub fn cancel_unknown(r: &Ref) -> Res<Step> {
    record::update(r, |s| {
        if s.cancel != Cancel::Requested { crate::refuse!("{}/{} has no cancel asked for", r.key.run, r.key.step); }
        s.cancel = Cancel::Unknown; s.touch(); Ok(())
    }).map(|(s, ())| s)
}
