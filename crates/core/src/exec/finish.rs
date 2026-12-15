//! The end of an attempt: its status and, for `completed`, its outcome, kept apart. `completed` is a technical end and
//! always carries an outcome; it needs the declared outputs published and verified and no cancel open. A `failed` or
//! `timed_out` end is no proof that the work stopped: it carries one, or is only recorded. What a workflow does with
//! an outcome is not decided here: the policy layer reads `status`, `outcome` and `barrier`.
use super::ids::Ref;
use super::manifest::verify_all;
use super::record::{self, Step, Usage};
use super::status::{Cancel, Outcome, Proof, ProofKind, Status};
use crate::err::Res;

pub struct End { pub status: Status, pub outcome: Option<Outcome>, pub proof: Option<Proof>, pub usage: Option<Usage> }
/// Ends (or pauses, `needs_human`) an attempt that is `running`, `needs_human` or `unknown`. From `unknown`, `failed` and
/// `timed_out` need a proof (otherwise `abandon`).
pub fn finish(r: &Ref, e: End) -> Res<Step> {
    record::update(r, |s| {
        match e.status {
            Status::Completed => {
                let Some(outcome) = e.outcome else { crate::refuse!("a completed execution says its outcome: approved, changes_required or inconclusive") };
                if e.proof.is_some() { crate::refuse!("a completed execution is proved by its result, not by another proof"); }
                if s.cancel != Cancel::None { crate::refuse!("{}/{} has a cancel open: settle it before a result is taken", r.key.run, r.key.step); }
                verify_all(s)?;
                s.prove(Proof::new(ProofKind::Result, "result"), Status::Completed)?; s.outcome = Some(outcome);
            }
            Status::Failed | Status::TimedOut => {
                if e.outcome.is_some() { crate::refuse!("only a completed execution has an outcome"); }
                match e.proof { Some(p) => s.prove(p, e.status)?, None if s.status == Status::Unknown => crate::refuse!("an unknown execution is ended with a proof, or given up (`abandon`)"), None => {} }
            }
            Status::NeedsHuman => if e.outcome.is_some() || e.proof.is_some() { crate::refuse!("needs_human has no outcome and no proof: the work is not over") },
            other => crate::refuse!("finish takes completed, failed, timed_out or needs_human, not {other:?}"),
        }
        s.go(e.status)?;
        if e.usage.is_some() { s.usage = e.usage; }
        Ok(())
    }).map(|(s, ())| s)
}
/// A person answered: a `needs_human` attempt is `running` again.
pub fn resume(r: &Ref) -> Res<Step> {
    record::update(r, |s| {
        if s.status != Status::NeedsHuman { crate::refuse!("{}/{} is {:?}, not waiting for a person: only evidence (`reconcile`) moves it to running", r.key.run, r.key.step, s.status); }
        s.go(Status::Running)
    }).map(|(s, ())| s)
}
/// The basic barrier before anything that follows this attempt: open only for a `completed` + `approved` result with its
/// outputs verified and no cancel. It is necessary and never enough: the policy (/51) decides, after validating the result
/// and its inputs. Closed says why.
pub fn barrier(s: &Step) -> Result<(), String> {
    if s.status != Status::Completed { return Err(format!("{:?}: not completed", s.status)); }
    if s.outcome != Some(Outcome::Approved) { return Err(format!("outcome {:?}: not approved", s.outcome)); }
    if s.cancel != Cancel::None { return Err(format!("cancel {:?}", s.cancel)); }
    if !s.proofs.iter().any(|p| p.kind == ProofKind::Result) { return Err("no result proof".into()); }
    verify_all(s).map_err(|e| e.msg)
}
