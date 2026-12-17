//! Starting an execution without ever starting it twice: the intent is written first (`launching`, with a claim of its
//! own), the effect runs with no lock held, and its session is linked only if the claim is still the current one. A
//! session that comes back too late is kept as evidence and changes nothing. What is `launching` or `unknown` is never
//! launched again: `reconcile` finds out what is there, and without evidence it stays `unknown`.
use super::begin::steps_of;
use super::ids::Ref;
use super::record::{self, Late, Step};
use super::status::{Cancel, Proof, ProofKind, Status};
use crate::err::{Error, Res};
use crate::store::files::with_lock;

/// The right to run one effect for one attempt.
#[derive(Clone, Debug)]
pub struct Claim { pub at: Ref, pub token: String }
/// What an effect says when it fails: that it never started (so the attempt ends, with that as proof) or that nobody can
/// tell (so the attempt is `unknown`).
pub enum EffectError { NotStarted(String), Unknown(String) }
pub enum Launched {
    /// The effect ran and its session is linked: the step is `running`.
    Started(Step),
    /// The effect ran, but the claim was no longer current (cancelled, reconciled): the session is only evidence.
    Late(Step),
    /// Not ours to start: the step was not `planned` (somebody holds the claim, or it is under way or over).
    Already(Step),
    /// The effect failed: the step is `failed` (never started) or `unknown`.
    Stopped(Step),
}
/// The claim, or the step as it is when it is not `planned`.
fn try_claim(r: &Ref) -> Res<Result<Claim, Step>> {
    with_lock(&r.lock(), || {
        let s = record::must(r)?;
        if s.status != Status::Planned { return Ok(Err(s)); }
        if s.cancel != Cancel::None { crate::refuse!("{}/{} has a cancel open and is not launched", r.key.run, r.key.step); }
        if super::cancel::run_cancelled(&r.key.run) { crate::refuse!("run {} was asked to stop: {} is not launched", r.key.run, r.key.step); }
        if s.spec.writes {
            if let Some(o) = steps_of(&r.key.run)?.iter().find(|o| o.at() != s.at() && o.spec.writes && o.spec.unit.id == s.spec.unit.id && o.status != Status::Planned && !o.free()) {
                crate::refuse!("unit {} is held by {}/{} ({:?}): there is no proof that its work stopped", s.spec.unit.id, o.step_id, o.attempt, o.status);
            }
        }
        let token = crate::util::uuid();
        let (_, ()) = record::update(r, |s| { s.claim = Some(token.clone()); s.go(Status::Launching) })?;
        Ok(Ok(Claim { at: r.clone(), token }))
    })
}
/// The intent: `planned` becomes `launching`, durable, and the lock is let go. Refused when the step is not `planned`, when a
/// cancel is open, or when another writing step of its unit is not known to be over.
pub fn claim_launch(r: &Ref) -> Res<Claim> {
    try_claim(r)?.map_err(|s| Error::refused(format!("{}/{} is {:?}, not planned: it is not launched again", r.key.run, r.key.step, s.status)))
}
/// May the row of this launch go one step further (be made, be asked for, be started)? Only while its step is not over, no cancel
/// is open, and the claim is the row's own. Asked inside the compare-and-set of each of those steps, under the row's own lock
/// (read, check, write; the effect runs after): a cancel written first is seen by any start that commits after it, and a start
/// that committed before it is seen by the cancel. No lock is held across an effect.
pub fn may_start(r: &Ref, claim: &str) -> Res<()> {
    let s = record::must(r)?;
    if s.claim.as_deref() != Some(claim) { crate::refuse!("{}/{} is not launched by this row any more", r.key.run, r.key.step); }
    if super::cancel::run_cancelled(&r.key.run) { crate::refuse!("run {} was asked to stop: nothing is started for {}", r.key.run, r.key.step); }
    if s.cancel != Cancel::None || s.status.terminal() { crate::refuse!("{}/{} is {:?} (cancel {:?}): nothing is started for it", r.key.run, r.key.step, s.status, s.cancel); }
    Ok(())
}
/// Links the session to the step if the claim is still the current one (`launching`, same claim, no cancel). Otherwise the
/// session is kept in `late` and nothing else changes: a cancelled or reconciled step is never brought back.
pub fn link(c: &Claim, session: &str) -> Res<(Step, bool)> {
    record::update(&c.at, |s| {
        if s.status == Status::Launching && s.claim.as_deref() == Some(&c.token) && s.cancel == Cancel::None {
            s.session = Some(session.into()); s.go(Status::Running)?; return Ok(true);
        }
        s.late.push(Late { session: session.into(), claim: c.token.clone(), at: crate::clock::now() }); s.touch();
        Ok(false)
    })
}
/// Runs `effect` once for this attempt: claim, effect with no lock held, link. A second `launch` of the same step, at the
/// same time or after a crash, finds the claim and does not run its effect. If the session cannot be recorded, the error
/// names it.
pub fn launch(r: &Ref, effect: impl FnOnce() -> Result<String, EffectError>) -> Res<Launched> {
    let c = match try_claim(r)? { Ok(c) => c, Err(s) => return Ok(Launched::Already(s)) };
    match effect() {
        Ok(session) => {
            let (s, linked) = link(&c, &session).map_err(|e| Error::new(format!("session {session} was started but could not be recorded: {e}")))?;
            Ok(if linked { Launched::Started(s) } else { Launched::Late(s) })
        }
        Err(e) => record::update(r, |s| {
            if s.status != Status::Launching || s.claim.as_deref() != Some(&c.token) { return Ok(()); }
            match e {
                EffectError::NotStarted(why) => {
                    s.prove(Proof::new(ProofKind::NeverStarted, &why), Status::Failed)?; s.go(Status::Failed)?;
                    if s.cancel != Cancel::None { s.cancel = Cancel::Confirmed; } // nothing started, so there is nothing left to stop
                    Ok(())
                }
                EffectError::Unknown(_) => s.go(Status::Unknown),
            }
        }).map(|(s, ())| Launched::Stopped(s)),
    }
}
/// What was found out about an execution whose result is not certain.
pub enum Evidence {
    /// A session of this execution is alive.
    Live(String),
    /// Its work is over: `SessionGone` or `NeverStarted` from an executor, `Operator` from a human (only for `unknown`).
    Ended(Proof),
    /// Nothing was found: that is not an answer.
    Nothing,
}
/// Settles a `launching`, `running` or `unknown` execution from evidence. `Live` reattaches (a different session than the
/// one linked is evidence only); `Ended` ends it with its proof; `Nothing` makes it `unknown`, never `failed`, never a reason
/// to launch again.
pub fn reconcile(r: &Ref, ev: Evidence) -> Res<Step> {
    record::update(r, |s| {
        if !matches!(s.status, Status::Launching | Status::Running | Status::Unknown) { crate::refuse!("{}/{} is {:?}: there is nothing to reconcile", r.key.run, r.key.step, s.status); }
        match ev {
            Evidence::Live(session) => match s.session.as_deref() {
                // another session than the one linked, or any while a cancel is open: evidence, never brought back
                x if s.cancel != Cancel::None || x.is_some_and(|x| x != session) => { s.late.push(Late { session, claim: s.claim.clone().unwrap_or_default(), at: crate::clock::now() }); s.touch(); }
                _ => {
                    if s.session.is_none() { s.session = Some(session); s.touch(); }
                    if s.status != Status::Running { s.go(Status::Running)?; }
                }
            },
            Evidence::Ended(p) => {
                if !matches!(p.kind, ProofKind::NeverStarted | ProofKind::SessionGone | ProofKind::Operator) { crate::refuse!("a {:?} proof does not settle a reconcile", p.kind); }
                s.prove(p, Status::Failed)?; s.go(Status::Failed)?;
            }
            Evidence::Nothing => if s.status != Status::Unknown { s.go(Status::Unknown)?; },
        }
        Ok(())
    }).map(|(s, ())| s)
}
/// The decision about an `unknown` execution: `reconcile`, for an execution that is `unknown` and no other.
pub fn resolve_unknown(r: &Ref, ev: Evidence) -> Res<Step> {
    with_lock(&r.lock(), || {
        let s = record::must(r)?;
        if s.status != Status::Unknown { crate::refuse!("{}/{} is {:?}, not unknown", r.key.run, r.key.step, s.status); }
        reconcile(r, ev)
    })
}
/// A human gives the attempt up without proof that its work stopped: it is `failed`, and its unit stays held and no new
/// attempt is made until a proof is added (`add_proof`).
pub fn abandon(r: &Ref) -> Res<Step> {
    record::update(r, |s| { if s.status != Status::Unknown { crate::refuse!("{}/{} is {:?}, not unknown", r.key.run, r.key.step, s.status); } s.go(Status::Failed) }).map(|(s, ())| s)
}
/// Late proof for an attempt that ended without one (`failed`, `timed_out`): it frees the unit and allows a new attempt.
pub fn add_proof(r: &Ref, p: Proof) -> Res<Step> {
    record::update(r, |s| {
        if !matches!(s.status, Status::Failed | Status::TimedOut) { crate::refuse!("{}/{} is {:?}: a proof is added only to a failed or timed out one", r.key.run, r.key.step, s.status); }
        if p.kind == ProofKind::CancelConfirmed && s.cancel != Cancel::None { s.cancel = Cancel::Confirmed; }
        let to = s.status; s.prove(p, to)
    }).map(|(s, ())| s)
}
