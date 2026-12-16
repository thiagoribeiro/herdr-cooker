//! Launching, reconciling, cancelling and releasing an execution: the effect runs once, an uncertain attempt is never
//! launched again, a terminal status is not proof that the work stopped, and a late session changes nothing. The effect
//! is a counter; the two-thread cases park it on a channel while the other thread works.
use crate::common;
use common::exec::*;
use common::*;
use std::sync::mpsc::channel;
use sw::exec::begin::{begin_step, next_attempt};
use sw::exec::cancel::{cancel_unknown, confirm_cancel, request_cancel};
use sw::exec::finish::{barrier, finish, resume, End};
use sw::exec::launch::{abandon, add_proof, claim_launch, launch, reconcile, resolve_unknown, EffectError, Evidence, Launched};
use sw::exec::record::{self, Step};
use sw::exec::status::{Cancel, Outcome, Proof, ProofKind, Status};

fn proof(k: ProofKind) -> Proof { Proof::new(k, "test") }
fn operator() -> Proof { Proof { by: Some("thiago".into()), ..proof(ProofKind::Operator) } }
fn now(r: &sw::exec::ids::Ref) -> Step { record::must(r).unwrap() }
fn ends(status: Status) -> End { End { status, outcome: None, proof: None, usage: None } }

#[test]
fn the_effect_runs_once_and_a_second_launch_finds_the_step_taken() {
    let _w = world();
    let r = planned("a", "u", true, &[]).at();
    let e = Effect::new();
    let Launched::Started(s) = launch(&r, e.ok("sess-1")).unwrap() else { panic!("not started") };
    assert_eq!((s.status, s.session.as_deref(), e.count()), (Status::Running, Some("sess-1"), 1));
    assert!(matches!(launch(&r, e.ok("sess-2")).unwrap(), Launched::Already(s) if s.session.as_deref() == Some("sess-1")));
    assert!(claim_launch(&r).is_err());
    assert_eq!(e.count(), 1);
}
#[test]
fn a_launch_cut_off_after_its_intent_is_never_launched_again_and_fails_closed() {
    let _w = world();
    let r = planned("a", "u", true, &[]).at();
    claim_launch(&r).unwrap(); // the intent is down; the process dies here
    let e = Effect::new();
    assert!(matches!(launch(&r, e.ok("s")).unwrap(), Launched::Already(s) if s.status == Status::Launching));
    // No PID, no missing result, no evidence at all is a reason to launch: the answer is `unknown`.
    assert_eq!(reconcile(&r, Evidence::Nothing).unwrap().status, Status::Unknown);
    assert!(matches!(launch(&r, e.ok("s")).unwrap(), Launched::Already(_)));
    assert!(next_attempt(&r).is_err() && claim_launch(&r).is_err());
    assert_eq!(e.count(), 0);
    // An operator's word without a name, or a result as proof, settle nothing.
    assert!(resolve_unknown(&r, Evidence::Ended(proof(ProofKind::Operator))).is_err());
    assert!(resolve_unknown(&r, Evidence::Ended(proof(ProofKind::Result))).is_err());
    assert!(resolve_unknown(&r, Evidence::Ended(proof(ProofKind::NeverStarted))).is_err(), "it was started: that proves nothing");
    let s = resolve_unknown(&r, Evidence::Live("sess-9".into())).unwrap();
    assert_eq!((s.status, s.session.as_deref()), (Status::Running, Some("sess-9")));
}
#[test]
fn an_effect_that_never_started_ends_with_proof_and_one_that_cannot_tell_is_unknown() {
    let _w = world();
    let r = planned("a", "u", true, &[]).at();
    let Launched::Stopped(s) = launch(&r, || Err(EffectError::NotStarted("herdr refused".into()))).unwrap() else { panic!() };
    assert!((s.status, s.free()) == (Status::Failed, true));
    let r2 = next_attempt(&r).unwrap().at();
    assert_eq!(r2.attempt, 2);
    let Launched::Stopped(s) = launch(&r2, || Err(EffectError::Unknown("socket closed".into()))).unwrap() else { panic!() };
    assert!((s.status, s.free()) == (Status::Unknown, false));
    assert!(next_attempt(&r2).is_err());
}
#[test]
fn a_claim_lets_the_lock_go_so_others_work_while_the_effect_is_out_and_a_late_session_is_only_evidence() {
    let _w = world();
    let (a, b) = (planned("a", "u1", true, &[]).at(), planned("b", "u2", true, &[]).at());
    let (entered, stop) = (channel::<()>(), channel::<()>());
    let a2 = a.clone();
    let t = std::thread::spawn(move || launch(&a2, || { entered.0.send(()).unwrap(); stop.1.recv().unwrap(); Ok("late-session".into()) }).unwrap());
    entered.1.recv().unwrap(); // the effect of `a` is out, parked
    assert_eq!(now(&a).status, Status::Launching);
    let e = Effect::new();
    assert!(matches!(launch(&a, e.ok("dup")).unwrap(), Launched::Already(_)), "a concurrent launch sees the intent");
    assert!(matches!(launch(&b, e.ok("b-session")).unwrap(), Launched::Started(_)), "another unit of the run goes on");
    assert_eq!(request_cancel(&a).unwrap().cancel, Cancel::Requested, "a cancel is not held up by the effect");
    assert_eq!(e.count(), 1);
    stop.0.send(()).unwrap();
    let Launched::Late(s) = t.join().unwrap() else { panic!("the session was linked after a cancel") };
    assert_eq!((s.status, s.cancel, s.session.clone()), (Status::Launching, Cancel::Requested, None));
    assert_eq!(s.late.len(), 1);
    assert_eq!(s.late[0].session, "late-session");
    // The session is still there to be stopped: it is found, and the cancel is confirmed with proof.
    let s = reconcile(&a, Evidence::Live("late-session".into())).unwrap();
    assert_eq!((s.status, s.session.clone(), s.late.len()), (Status::Launching, None, 2), "with a cancel open a session seen is evidence, never brought back");
    assert_eq!(confirm_cancel(&a, proof(ProofKind::CancelConfirmed)).unwrap().status, Status::Cancelled);
}
#[test]
fn a_session_that_comes_back_after_a_reconcile_does_not_bring_the_step_back() {
    let _w = world();
    let r = planned("a", "u", true, &[]).at();
    let c = claim_launch(&r).unwrap();
    reconcile(&r, Evidence::Nothing).unwrap();
    let (s, linked) = sw::exec::launch::link(&c, "slow").unwrap();
    assert!(!linked);
    assert_eq!((s.status, s.session, s.late.len()), (Status::Unknown, None, 1));
    // A new claim cannot take the old one's place either.
    let r2 = planned("b", "u2", true, &[]).at();
    let c1 = claim_launch(&r2).unwrap();
    reconcile(&r2, Evidence::Ended(proof(ProofKind::NeverStarted))).unwrap();
    assert_eq!(sw::exec::launch::link(&c1, "x").unwrap().0.status, Status::Failed);
}
#[test]
fn failed_and_timed_out_alone_do_not_free_the_unit_or_allow_a_new_attempt() {
    let _w = world();
    for (name, end, unit) in [("f", Status::Failed, "u1"), ("t", Status::TimedOut, "u2")] {
        let r = running(name, unit, true, &[]);
        let next = planned(&format!("{name}2"), unit, true, &[]).at();
        finish(&r, ends(end)).unwrap();
        assert!(next_attempt(&r).is_err(), "{end:?}");
        assert!(launch(&next, || Ok("x".into())).is_err(), "{end:?}: a second writer in the unit");
        add_proof(&r, proof(ProofKind::SessionGone)).unwrap();
        assert!(add_proof(&r, proof(ProofKind::Result)).is_err());
        assert!(matches!(launch(&next, || Ok("x".into())).unwrap(), Launched::Started(_)), "{end:?} with proof");
        assert_eq!(next_attempt(&r).unwrap().attempt, 2);
    }
}
#[test]
fn unknown_needs_human_and_an_open_cancel_hold_the_unit_and_a_plain_abandon_does_not_free_it() {
    let _w = world();
    let held = running("h", "u", true, &[]);
    let other = planned("o", "u", true, &[]).at();
    let reader = planned("rd", "u", false, &[]).at();
    let blocked = |why: &str| { assert!(claim_launch(&other).is_err(), "{why}"); assert!(next_attempt(&held).is_err(), "{why}"); };
    finish(&held, ends(Status::NeedsHuman)).unwrap(); blocked("needs_human");
    sw::exec::finish::finish(&held, ends(Status::Running)).unwrap_err();
    record::update(&held, |s| s.go(Status::Running)).unwrap();
    request_cancel(&held).unwrap(); blocked("cancel requested");
    cancel_unknown(&held).unwrap(); blocked("cancel unknown");
    reconcile(&held, Evidence::Nothing).unwrap(); blocked("unknown");
    assert!(matches!(launch(&reader, || Ok("r".into())).unwrap(), Launched::Started(_)), "a step that only reads is not held back");
    assert_eq!(abandon(&held).unwrap().status, Status::Failed);
    blocked("abandoned without proof");
    let s = add_proof(&held, proof(ProofKind::CancelConfirmed)).unwrap();
    assert_eq!((s.cancel, s.free()), (Cancel::Confirmed, true));
    assert!(claim_launch(&other).is_ok());
}
#[test]
fn an_operator_who_names_themself_can_end_an_unknown_attempt_and_it_is_recorded_as_theirs() {
    let _w = world();
    let r = planned("a", "u", true, &[]).at();
    claim_launch(&r).unwrap();
    reconcile(&r, Evidence::Nothing).unwrap();
    let s = resolve_unknown(&r, Evidence::Ended(operator())).unwrap();
    assert_eq!((s.status, s.free(), s.proofs[0].by.as_deref()), (Status::Failed, true, Some("thiago")));
    assert!(next_attempt(&r).is_ok());
    assert!(resolve_unknown(&r, Evidence::Nothing).is_err(), "it is not unknown any more");
}
#[test]
fn the_barrier_is_open_for_an_approved_verified_result_and_closed_for_everything_else() {
    let _w = world();
    let done = |name: &str, unit: &str, o: Outcome| { let r = running(name, unit, true, &[]); finish(&r, End { outcome: Some(o), ..ends(Status::Completed) }).unwrap() };
    let ok = done("ok", "u1", Outcome::Approved);
    assert_eq!(barrier(&ok), Ok(()));
    assert!(next_attempt(&ok.at()).is_err(), "a completed attempt is not tried again");
    assert!(barrier(&done("cr", "u2", Outcome::ChangesRequired)).unwrap_err().contains("not approved"));
    assert!(barrier(&done("in", "u3", Outcome::Inconclusive)).is_err());
    for (n, st) in [("f", Status::Failed), ("t", Status::TimedOut), ("h", Status::NeedsHuman)] {
        let r = running(n, &format!("v{n}"), true, &[]);
        assert!(barrier(&finish(&r, ends(st)).unwrap()).is_err(), "{st:?}");
    }
    let u = running("un", "u4", true, &[]); reconcile(&u, Evidence::Nothing).unwrap();
    assert!(barrier(&now(&u)).is_err());
    let c = running("c", "u5", true, &[]); request_cancel(&c).unwrap();
    assert!(finish(&c, End { outcome: Some(Outcome::Approved), ..ends(Status::Completed) }).is_err(), "a result is not taken while a cancel is open");
    confirm_cancel(&c, proof(ProofKind::CancelConfirmed)).unwrap();
    assert!(barrier(&now(&c)).is_err());
    assert!(barrier(&planned("p", "u6", true, &[])).is_err());
}
#[test]
fn cancel_is_asked_then_confirmed_with_proof_and_a_step_never_launched_is_cancelled_by_that_proof() {
    let _w = world();
    let r = planned("a", "u", true, &[]).at();
    assert!(confirm_cancel(&r, proof(ProofKind::NeverStarted)).is_err(), "no cancel asked for");
    request_cancel(&r).unwrap(); request_cancel(&r).unwrap();
    assert!(claim_launch(&r).is_err(), "a cancelled-to-be step is not launched");
    assert!(confirm_cancel(&r, proof(ProofKind::Result)).is_err());
    let s = confirm_cancel(&r, proof(ProofKind::NeverStarted)).unwrap();
    assert_eq!((s.status, s.cancel, s.free()), (Status::Cancelled, Cancel::Confirmed, true));
    assert!(request_cancel(&r).is_err() && next_attempt(&r).is_err());
    let l = planned("b", "u", true, &[]).at();
    claim_launch(&l).unwrap(); request_cancel(&l).unwrap();
    assert_eq!(confirm_cancel(&l, proof(ProofKind::CancelConfirmed)).unwrap().status, Status::Cancelled, "a launching step is cancelled by its proof");
    assert!(begin_step(&key("b"), spec("u", true, &[])).is_ok());
}
#[test]
fn many_threads_asking_to_launch_the_same_step_run_one_effect() {
    let _w = world();
    let r = planned("a", "u", true, &[]).at();
    let runs = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let started: Vec<bool> = (0..6).map(|_| { let (r, n) = (r.clone(), runs.clone()); std::thread::spawn(move || {
        matches!(launch(&r, || { n.fetch_add(1, std::sync::atomic::Ordering::SeqCst); Ok("s".into()) }).unwrap(), Launched::Started(_))
    }) }).collect::<Vec<_>>().into_iter().map(|t| t.join().unwrap()).collect();
    assert_eq!((started.iter().filter(|s| **s).count(), runs.load(std::sync::atomic::Ordering::SeqCst)), (1, 1));
    assert_eq!(now(&r).status, Status::Running);
}
#[test]
fn an_unknown_attempt_is_reattached_to_its_own_session_and_a_waiting_one_goes_on_when_answered() {
    let _w = world();
    let r = running("a", "u", true, &[]);
    reconcile(&r, Evidence::Nothing).unwrap();
    assert_eq!(now(&r).status, Status::Unknown);
    let s = resolve_unknown(&r, Evidence::Live("s".into())).unwrap();
    assert_eq!((s.status, s.session.as_deref(), s.late.len()), (Status::Running, Some("s"), 0));
    let rev = s.rev;
    assert_eq!(reconcile(&r, Evidence::Live("s".into())).unwrap().rev, rev, "the same evidence again writes nothing");
    assert_eq!(reconcile(&r, Evidence::Live("other".into())).unwrap().late.len(), 1);
    finish(&r, ends(Status::NeedsHuman)).unwrap();
    assert!(resume(&r).is_ok() && resume(&r).is_err());
    assert_eq!(now(&r).status, Status::Running);
    // `resume` answers a person and nothing else: an unknown or launching attempt only moves on evidence.
    reconcile(&r, Evidence::Nothing).unwrap();
    assert!(resume(&r).is_err());
    assert_eq!(now(&r).status, Status::Unknown);
    let l = planned("l", "u2", true, &[]).at();
    claim_launch(&l).unwrap();
    assert!(resume(&l).is_err());
    assert_eq!((now(&l).status, now(&l).session), (Status::Launching, None));
    assert!(resume(&planned("p", "u3", true, &[]).at()).is_err());
}
#[test]
fn a_cancel_asked_while_the_effect_is_out_is_settled_by_an_effect_that_never_started() {
    let _w = world();
    let r = planned("a", "u", true, &[]).at();
    let r2 = r.clone();
    let Launched::Stopped(s) = launch(&r, move || { request_cancel(&r2).unwrap(); Err(EffectError::NotStarted("refused".into())) }).unwrap() else { panic!() };
    assert_eq!((s.status, s.cancel, s.free()), (Status::Failed, Cancel::Confirmed, true));
}
