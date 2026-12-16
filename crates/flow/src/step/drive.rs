//! Following a step to the end, with no board and no engine (`agent run`). One `tick` is one look: a step not launched is
//! launched once; one launching, running or unknown is reconciled with what herdr says (never launched again, never prompted
//! again: a second `run`, or one after the wrapper died, finds its session); one that waits for a person is read from its row.
//! `wait` repeats it until the step is over, or needs a person, or its state cannot be told. The wrapper's own fate is not the
//! step's: asked to cancel it cancels (with proof), asked to let go it leaves the step as it is.
use super::cancel::{cancel, Cause, Settled};
use super::{mark, settle, start};
use crate::err::Res;
use crate::exec::ids::Ref;
use crate::exec::record::{self, Step};
use crate::exec::status::{Cancel, Status};
use std::path::Path;

/// What the one that waits is asked to do meanwhile.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Ask { Go, Cancel, Detach }
static ASKED: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
/// A cancel that was asked for stays asked: a later SIGINT or SIGHUP (letting go) never takes it back.
pub extern "C" fn on_signal(sig: libc::c_int) { ASKED.fetch_max(if sig == libc::SIGTERM { 2 } else { 1 }, std::sync::atomic::Ordering::SeqCst); }
/// From now on this process's own signals are answers: SIGTERM asks for the cancel, SIGINT and SIGHUP (a closed terminal) only let go.
pub fn watch_signals() { unsafe { for s in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] { libc::signal(s, on_signal as *const () as usize); } } }
/// What the signals said.
pub fn asked() -> Ask { match ASKED.load(std::sync::atomic::Ordering::SeqCst) { 2 => Ask::Cancel, 1 => Ask::Detach, _ => Ask::Go } }
pub struct Job<'a> { pub repo: &'a Path, pub at: Ref, pub prompt: String, pub timeout_ms: Option<i64> }
/// Over for the one that waits: finished, or in need of a person, or not known.
pub fn over(s: &Step) -> bool { s.status.terminal() || matches!(s.status, Status::NeedsHuman | Status::Unknown) || s.cancel != Cancel::None }
fn settled(s: Step) -> Res<Settled> { Ok(Settled { step: s, needs: vec![] }) }
pub fn tick(j: &Job) -> Res<Settled> {
    let s = record::must(&j.at)?;
    // The time counts for the whole attempt: also a step still launching (its row queued behind a slot or the budget).
    let live = !s.status.terminal() && s.status != Status::Planned;
    if live && s.cancel == Cancel::None && j.timeout_ms.is_some_and(|ms| crate::clock::now() - s.created_at >= ms) { return cancel(&j.at, Cause::TimeOut); }
    match s.status {
        Status::Planned if s.cancel == Cancel::None => { start::start(j.repo, &j.at, &j.prompt)?; settled(record::must(&j.at)?) }
        Status::Launching | Status::Running | Status::Unknown => settled(settle::reconcile(&j.at)?),
        Status::NeedsHuman => { if let Some(t) = mark::row_of(&j.at) { settle::settle(crate::json::Js::s(&t, "id")); } settled(record::must(&j.at)?) }
        _ => settled(s),
    }
}
/// Looks, and looks again, until the step is over. `ask` is read before each look.
pub fn wait(j: &Job, ask: &dyn Fn() -> Ask) -> Res<Settled> {
    let mut last = None;
    loop {
        match ask() {
            Ask::Cancel => return cancel(&j.at, Cause::Asked),
            Ask::Detach => return settled(record::must(&j.at)?),
            Ask::Go => {}
        }
        let r = tick(j)?;
        if last != Some((r.step.status, r.step.cancel)) { eprintln!("{}/{} #{}-{}: {:?}", r.step.run_id, r.step.step_id, r.step.iteration, r.step.attempt, r.step.status); last = Some((r.step.status, r.step.cancel)); }
        if over(&r.step) { return Ok(r); }
        crate::clock::pause(1000);
    }
}
