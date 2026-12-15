//! A crash at each boundary of a write: the five phases of a durable write (`durable::inject`) at each place the contract
//! writes (make a step, claim a launch, link a session, finish), and a repeat after each. Before the rename the old record
//! stays; after it the new one is in place and said not to be confirmed; either way nothing runs twice.
use crate::common;
use common::exec::*;
use common::*;
use sw::exec::begin::{begin_step, latest, next_attempt};
use sw::exec::finish::{finish, End};
use sw::exec::launch::{launch, reconcile, EffectError, Evidence, Launched};
use sw::exec::record;
use sw::exec::status::{Outcome, Status};
use sw::store::durable::{inject, Phase};

const BEFORE: [Phase; 4] = [Phase::Create, Phase::Write, Phase::SyncFile, Phase::Rename];

#[test]
fn making_a_step_is_whole_or_not_there_and_asking_again_never_makes_two() {
    let _w = world();
    sw::exec::begin::create_run("r1", refs()).unwrap();
    for ph in BEFORE {
        inject(Some(ph));
        assert!(begin_step(&key("a"), spec("u", true, &[])).is_err(), "{ph:?}");
        inject(None);
        assert!(latest(&key("a")).unwrap().is_none(), "{ph:?}");
        let dir = key("a").at(1).dir();
        assert!(!dir.exists() || std::fs::read_dir(&dir).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().ends_with(".tmp")), "{ph:?}");
    }
    inject(Some(Phase::SyncDir));
    assert!(begin_step(&key("a"), spec("u", true, &[])).unwrap_err().msg.contains("not confirmed"));
    inject(None);
    let there = latest(&key("a")).unwrap().unwrap();
    assert_eq!((there.attempt, there.rev), (1, 1));
    assert_eq!(begin_step(&key("a"), spec("u", true, &[])).unwrap(), there);
}
#[test]
fn a_crash_while_the_intent_is_written_never_runs_the_effect_and_after_the_rename_it_is_never_run_again() {
    let _w = world();
    let r = planned("a", "u", true, &[]).at();
    let e = Effect::new();
    for ph in BEFORE {
        inject(Some(ph));
        assert!(launch(&r, e.ok("s")).is_err(), "{ph:?}");
        inject(None);
        assert_eq!((record::must(&r).unwrap().status, e.count()), (Status::Planned, 0), "{ph:?}");
    }
    inject(Some(Phase::SyncDir));
    assert!(launch(&r, e.ok("s")).is_err());
    inject(None);
    assert_eq!((record::must(&r).unwrap().status, e.count()), (Status::Launching, 0), "the intent is down, the effect did not run");
    assert!(matches!(launch(&r, e.ok("s")).unwrap(), Launched::Already(_)));
    assert_eq!(e.count(), 0, "a repeat after the crash does not launch: it reconciles");
}
#[test]
fn a_crash_while_the_session_is_linked_keeps_the_intent_and_the_session_is_named_in_the_error() {
    let _w = world();
    let e = Effect::new();
    for (i, ph) in BEFORE.into_iter().chain([Phase::SyncDir]).enumerate() {
        let r = planned(&format!("s{i}"), &format!("u{i}"), true, &[]).at();
        let n = e.runs.clone();
        let err = launch(&r, move || { inject(Some(ph)); n.set(n.get() + 1); Ok("sess-x".into()) }).err().expect("the link fails");
        inject(None);
        assert!(err.msg.contains("sess-x"), "{ph:?}: {}", err.msg);
        let s = record::must(&r).unwrap();
        if ph == Phase::SyncDir { assert_eq!((s.status, s.session.as_deref()), (Status::Running, Some("sess-x")), "in place"); }
        else {
            assert_eq!((s.status, s.session.clone()), (Status::Launching, None), "{ph:?}");
            let s = reconcile(&r, Evidence::Live("sess-x".into())).unwrap();
            assert_eq!((s.status, s.session.as_deref()), (Status::Running, Some("sess-x")));
        }
        assert!(matches!(launch(&r, e.ok("again")).unwrap(), Launched::Already(_)));
        assert_eq!(e.count(), i as u32 + 1, "{ph:?}: one effect per step, never a second");
    }
}
#[test]
fn a_crash_while_a_result_is_written_keeps_the_running_step_and_after_the_rename_the_result_is_there_once() {
    let _w = world();
    let end = || End { status: Status::Completed, outcome: Some(Outcome::Approved), proof: None, usage: None };
    let r = running("a", "u", true, &[]);
    let before = record::must(&r).unwrap();
    for ph in BEFORE {
        inject(Some(ph));
        assert!(finish(&r, end()).is_err(), "{ph:?}");
        inject(None);
        assert_eq!(record::must(&r).unwrap(), before, "{ph:?}");
    }
    inject(Some(Phase::SyncDir));
    assert!(finish(&r, end()).unwrap_err().msg.contains("not confirmed"));
    inject(None);
    let s = record::must(&r).unwrap();
    assert_eq!((s.status, s.outcome, s.proofs.len(), s.rev), (Status::Completed, Some(Outcome::Approved), 1, before.rev + 1));
    assert!(finish(&r, end()).is_err(), "the result is not taken twice");
    assert_eq!(record::must(&r).unwrap(), s);
}
#[test]
fn a_crash_while_a_new_attempt_is_made_never_lets_asking_again_rewrite_the_one_before() {
    let _w = world();
    let r = planned("a", "u", true, &[]).at();
    launch(&r, || Err(EffectError::NotStarted("no".into()))).unwrap();
    let failed = record::must(&r).unwrap();
    let e = Effect::new();
    for ph in BEFORE {
        inject(Some(ph));
        assert!(next_attempt(&r).is_err(), "{ph:?}");
        inject(None);
        // Whatever the failed write left in the folder of attempt 2, the step asked for again is attempt 1, as it was.
        assert_eq!(begin_step(&key("a"), spec("u", true, &[])).unwrap(), failed, "{ph:?}");
        assert!(matches!(launch(&r, e.ok("s")).unwrap(), Launched::Already(_)), "{ph:?}");
        assert_eq!(latest(&key("a")).unwrap().unwrap().attempt, 1);
    }
    assert_eq!(e.count(), 0);
    inject(Some(Phase::SyncDir));
    assert!(next_attempt(&r).unwrap_err().msg.contains("not confirmed"));
    inject(None);
    let two = next_attempt(&r).unwrap();
    assert_eq!((two.attempt, two.rev), (2, 1));
    assert_eq!(begin_step(&key("a"), spec("u", true, &[])).unwrap(), two);
    assert_eq!(record::must(&r).unwrap(), failed, "attempt 1 is not touched");
}
