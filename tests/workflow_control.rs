//! Stopping and trying again: a run's stop is written before the engine is asked and holds against every later start, in either order;
//! a step is tried again only by a person, inside the policy, once per attempt; what is not known stays unknown.
use crate::common;
use common::workflow::*;
use common::*;
use serde_json::json;
use sw::json::*;
use sw::workflow::{control, effect, project};

fn state(f: &Wf) -> String { let (st, dag) = project::load(&f.run).unwrap(); project::project(&st, &dag, &*f.eng).unwrap().s("state").to_string() }

#[test]
fn a_run_cancelled_while_queued_is_cancelled_and_nothing_starts_after_it_in_either_order() {
    let f = started(json!({}));
    assert_eq!(state(&f), "queued");
    let v = control::cancel(&*f.eng, "r1").unwrap();
    assert!(sw::exec::cancel::run_cancelled("r1") && f.eng.count("stop") == 1, "{v}");
    assert_eq!(state(&f), "cancelled");
    // a wrapper the engine already had in hand: it starts nothing
    assert!(sw::workflow::step::run("r1", "implement", "implement", &|| sw::step::drive::Ask::Go).unwrap().is_none());
    assert!(sw::exec::begin::steps_of("r1").unwrap().is_empty());
    // asked again: the same, and the engine is asked to stop again harmlessly
    control::cancel(&*f.eng, "r1").unwrap();
    assert_eq!(state(&f), "cancelled");
}
#[test]
fn a_step_running_when_the_stop_comes_is_stopped_and_proved_or_the_run_needs_a_person() {
    let f = started(json!({}));
    f.eng.says("r1", "running", &[]);
    let s = f.made("implement", "implement");
    f.w.script(json!({ "worker": [{ "status": "working" }] }));
    let id = common::step::start(&f.w, &s.at());
    common::step::settle_row(&id);
    let v = control::cancel(&*f.eng, "r1").unwrap();
    assert!(v.at("needs").is_array(), "{v}");
    f.eng.says("r1", "aborted", &[]);
    let s = project::project(&f.st(), &project::load("r1").unwrap().1, &*f.eng).unwrap();
    assert!(["cancelled", "requires_intervention"].contains(&s.s("state")), "{s}");
}
#[test]
fn an_engine_that_will_not_stop_is_said_and_the_runs_own_stop_still_holds() {
    let f = started(json!({}));
    f.eng.down.set(true);
    let v = control::cancel(&*f.eng, "r1").unwrap();
    assert!(v.s("engine_stop").contains("did not take the stop"), "{v}");
    assert!(sw::exec::cancel::run_cancelled("r1"));
    assert_eq!(state(&f), "unknown", "an engine that cannot be asked says nothing");
}
#[test]
fn a_failed_step_is_tried_again_by_a_person_once_per_attempt_and_inside_max_retries() {
    let f = started(json!({ "max_retries": 1 }));
    f.eng.says("r1", "running", &[]);
    assert!(control::retry(&*f.eng, "r1", "implement").is_err(), "a running run is not retried");
    // the step failed with proof it never started
    let s = f.made("implement", "implement");
    sw::exec::seal::baseline(&s.at(), || sw::exec::seal::take(std::path::Path::new(&s.spec.unit.worktree), &[], "r1")).unwrap();
    sw::exec::launch::claim_launch(&s.at()).unwrap();
    sw::exec::finish::finish(&s.at(), sw::exec::finish::End { status: sw::exec::status::Status::Failed, outcome: None, proof: Some(sw::exec::status::Proof::new(sw::exec::status::ProofKind::NeverStarted, "test")), usage: None }).unwrap();
    f.eng.says("r1", "failed", &[("implement", "failed")]);
    let v = state(&f);
    assert_eq!(v, "failed");
    control::retry(&*f.eng, "r1", "implement").unwrap();
    assert_eq!(f.eng.count("retry:implement"), 1);
    assert_eq!(sw::exec::begin::steps_of("r1").unwrap().iter().filter(|s| s.step_id == "implement").count(), 2, "attempt 2 was made");
    f.eng.says("r1", "failed", &[("implement", "failed")]);
    // the same ask for the same attempt asks the engine nothing again
    let _ = control::retry(&*f.eng, "r1", "implement");
    assert_eq!(f.eng.count("retry:implement"), 1);
    sw::exec::policy::revoke(&f.policy).unwrap();
    assert!(control::retry(&*f.eng, "r1", "implement").is_err(), "nothing is tried under a revoked policy");
}
#[test]
fn a_call_to_the_engine_whose_outcome_is_not_known_is_not_repeated_until_a_person_settles_it() {
    let f = started(json!({}));
    f.eng.says("r1", "running", &[]);
    f.to_human("changes_required");
    f.eng.says("r1", "failed", &[("review", "failed")]);
    let st = f.st();
    // a rerun whose claim has no receipt and whose holder is gone: unknown
    effect::once("r1", "retry-implement-1", &json!({}), || effect::Eff::Unsure("cut".into()), |_| effect::Recon::NotHappened).unwrap();
    assert!(control::rerun(&*f.eng, &st, "implement", "1").is_err());
    assert_eq!(f.eng.count("retry:implement"), 0);
    control::settle("r1", "retry-implement-1", true).unwrap();
    control::rerun(&*f.eng, &st, "implement", "1").unwrap();
    assert_eq!(f.eng.count("retry:implement"), 0, "a person said it happened: never asked again");
    assert!(control::settle("r1", "retry-implement-1", false).is_err(), "settled is settled");
}
#[test]
fn a_run_asked_to_stop_makes_no_step_or_attempt_even_under_the_contracts_own_calls() {
    let f = started(json!({}));
    let s = f.made("implement", "implement");
    sw::exec::seal::baseline(&s.at(), || sw::exec::seal::take(std::path::Path::new(&s.spec.unit.worktree), &[], "r1")).unwrap();
    sw::exec::launch::claim_launch(&s.at()).unwrap();
    let proof = Some(sw::exec::status::Proof::new(sw::exec::status::ProofKind::NeverStarted, "test"));
    sw::exec::finish::finish(&s.at(), sw::exec::finish::End { status: sw::exec::status::Status::Failed, outcome: None, proof, usage: None }).unwrap();
    sw::exec::cancel::request_run_cancel("r1").unwrap();
    // a step with no record yet and a new attempt are refused; what exists is read as it was
    let other = sw::exec::ids::Key::new("r1", "review", 0).unwrap();
    assert!(sw::exec::begin::begin_step(&other, s.spec.clone()).err().unwrap().msg.contains("asked to stop"));
    assert_eq!(sw::exec::begin::begin_step(&s.at().key, s.spec.clone()).unwrap().at().attempt, 1, "a replay of what exists is still a replay");
    assert!(sw::exec::begin::next_attempt(&s.at()).err().unwrap().msg.contains("asked to stop"), "no new attempt of a failed step");
}
#[test]
fn a_launch_already_claimed_when_the_run_is_asked_to_stop_goes_no_further() {
    let f = started(json!({}));
    let s = f.made("implement", "implement");
    sw::exec::seal::baseline(&s.at(), || sw::exec::seal::take(std::path::Path::new(&s.spec.unit.worktree), &[], "r1")).unwrap();
    let claim = sw::exec::launch::claim_launch(&s.at()).unwrap();
    sw::exec::launch::may_start(&s.at(), &claim.token).unwrap();
    sw::exec::cancel::request_run_cancel("r1").unwrap();
    assert!(sw::exec::launch::may_start(&s.at(), &claim.token).err().unwrap().msg.contains("asked to stop"));
}
