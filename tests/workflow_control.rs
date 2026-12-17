//! Stopping and trying again: a run's stop is written before the engine is asked and holds against every later start, in either order;
//! a step is tried again only by a person, inside the policy, once per attempt; what is not known stays unknown.
use crate::common;
use common::workflow::*;
use serde_json::json;
use sw::json::*;
use sw::workflow::{control, effect, project};

fn state(f: &Wf) -> String { let (st, dag) = project::load(&f.run).unwrap(); project::project(&st, &dag, &*f.eng).unwrap().s("state").to_string() }

#[test]
fn a_run_cancelled_while_queued_is_cancelled_and_nothing_starts_after_it_in_either_order() {
    let f = started(json!({}));
    assert_eq!(state(&f), "queued");
    let v = control::cancel("r1", Some(&*f.eng)).unwrap();
    assert!(sw::exec::cancel::run_cancelled("r1") && f.eng.count("stop") == 1, "{v}");
    assert_eq!(state(&f), "cancelled");
    // a wrapper the engine already had in hand: it starts nothing
    assert!(sw::workflow::step::run("r1", "implement", "implement", &|| sw::step::drive::Ask::Go).unwrap().is_none());
    assert!(sw::exec::begin::steps_of("r1").unwrap().is_empty());
    // asked again: the same, and the engine is asked to stop again harmlessly
    control::cancel("r1", Some(&*f.eng)).unwrap();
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
    let v = control::cancel("r1", Some(&*f.eng)).unwrap();
    assert!(v.at("needs").is_array(), "{v}");
    f.eng.says("r1", "aborted", &[]);
    let s = project::project(&f.st(), &project::load("r1").unwrap().1, &*f.eng).unwrap();
    assert!(["cancelled", "requires_intervention"].contains(&s.s("state")), "{s}");
}
#[test]
fn an_engine_that_will_not_stop_is_said_and_the_runs_own_stop_still_holds() {
    let f = started(json!({}));
    f.eng.down.set(true);
    let v = control::cancel("r1", Some(&*f.eng)).unwrap();
    assert!(v.s("engine_stop").contains("did not take the stop"), "{v}");
    assert!(sw::exec::cancel::run_cancelled("r1"));
    assert_eq!(state(&f), "unknown", "an engine that cannot be asked says nothing");
}
#[test]
fn the_cancel_command_still_blocks_launches_when_the_dagu_binary_is_missing() {
    let f = started(json!({}));
    let missing = f.w.base.join("no-dagu");
    let _e = common::scoped_env(&f.w, &[("HERDR_COOKER_DAGU", missing.to_str().unwrap())]);
    sw::workflow::dagu::set_fake(None);
    assert_eq!(sw::cli::main(vec!["workflow".into(), "cancel".into(), f.run.clone()]), 0);
    assert!(sw::exec::cancel::run_cancelled(&f.run));
    assert!(sw::workflow::step::run("r1", "implement", "implement", &|| sw::step::drive::Ask::Go).unwrap().is_none());
}
#[test]
fn a_failed_step_is_tried_again_by_a_person_once_per_attempt_and_inside_max_retries() {
    let f = started(json!({ "max_retries": 1 }));
    f.eng.says("r1", "running", &[]);
    assert!(control::retry(&*f.eng, "r1", "implement", None).is_err(), "a running run is not retried");
    // the step failed with proof it never started
    let s = f.made("implement", "implement");
    sw::exec::seal::baseline(&s.at(), || sw::exec::seal::take(std::path::Path::new(&s.spec.unit.worktree), &[], "r1")).unwrap();
    sw::exec::launch::claim_launch(&s.at()).unwrap();
    sw::exec::finish::finish(&s.at(), sw::exec::finish::End { status: sw::exec::status::Status::Failed, outcome: None, proof: Some(sw::exec::status::Proof::new(sw::exec::status::ProofKind::NeverStarted, "test")), usage: None }).unwrap();
    f.eng.says("r1", "failed", &[("implement", "failed")]);
    let v = state(&f);
    assert_eq!(v, "failed");
    let (_, reserved) = sw::policy::decide::apply(&sw::exec::record::must(&s.at()).unwrap(), None).unwrap();
    assert_eq!(reserved.unwrap().attempt, 2, "simulate a crash after reserving the next attempt");
    *f.eng.refuse.borrow_mut() = Some("retry rejected".into());
    assert!(control::retry(&*f.eng, "r1", "implement", None).unwrap_err().msg.contains("retry rejected"));
    *f.eng.refuse.borrow_mut() = None;
    control::retry(&*f.eng, "r1", "implement", None).unwrap();
    assert_eq!(f.eng.count("retry:implement"), 1);
    assert_eq!(sw::exec::begin::steps_of("r1").unwrap().iter().filter(|s| s.step_id == "implement").count(), 2, "attempt 2 was made");
    f.eng.says("r1", "failed", &[("implement", "failed")]);
    // the same ask for the same attempt asks the engine nothing again
    control::retry(&*f.eng, "r1", "implement", None).unwrap();
    assert_eq!(f.eng.count("retry:implement"), 1);
    sw::exec::policy::revoke(&f.policy).unwrap();
    assert!(control::retry(&*f.eng, "r1", "implement", None).is_err(), "nothing is tried under a revoked policy");
}
#[test]
fn check_retry_refuses_missing_results_and_requests_for_changes_before_calling_the_engine() {
    let f = started(json!({}));
    f.agent("implement", "implement", "approved", &[("impl.md", "done\n")]);
    f.eng.says("r1", "failed", &[("tests", "failed")]);
    let retry = || control::retry(&*f.eng, "r1", "tests", None);
    assert!(retry().unwrap_err().msg.contains("no result"));
    f.checked("tests", false);
    assert!(retry().unwrap_err().msg.contains("not a technical failure"));
    assert_eq!(f.eng.count("retry:tests"), 0);
    assert_eq!(sw::workflow::check::attempt("r1", "tests", 0).unwrap(), 1);
}

#[test]
fn check_retry_resumes_its_reservation_and_refuses_an_active_check_or_an_exhausted_limit() {
    let f = started(json!({ "max_retries": 1 }));
    f.agent("implement", "implement", "approved", &[("impl.md", "done\n")]);
    f.eng.says("r1", "failed", &[("tests", "failed")]);
    effect::once("r1", "check-tests-0-1", &json!({}), || effect::Eff::Done(json!({ "status": "failed" })), |_| unreachable!()).unwrap();
    let retry = || control::retry(&*f.eng, "r1", "tests", None);
    *f.eng.refuse.borrow_mut() = Some("Dagu refusal".into());
    assert!(retry().unwrap_err().msg.contains("Dagu refusal"));
    assert_eq!(sw::workflow::check::attempt("r1", "tests", 0).unwrap(), 2);

    *f.eng.refuse.borrow_mut() = None;
    retry().unwrap();
    assert_eq!(f.eng.count("retry:tests"), 1);
    f.eng.says("r1", "failed", &[("tests", "failed")]);

    let key = "check-tests-0-2";
    effect::once("r1", key, &json!({}), || effect::Eff::Unsure("check started".into()), |_| unreachable!()).unwrap();
    assert!(retry().unwrap_err().msg.contains("no result"));
    effect::once("r1", key, &json!({}), || unreachable!(),
        |_| effect::Recon::Happened(json!({ "status": "failed" }))).unwrap();
    assert!(retry().unwrap_err().msg.contains("max_retries"));
    assert_eq!(f.eng.count("retry:tests"), 1);
    assert_eq!(sw::workflow::check::attempt("r1", "tests", 0).unwrap(), 2);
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
#[test]
fn a_completed_wrapper_cannot_skip_an_uncertain_replay_and_replay_advances_only_with_engine_evidence() {
    let f = started(json!({}));
    f.agent("implement", "implement", "approved", &[("impl.md", "done\n")]);
    f.eng.says("r1", "failed", &[("implement", "failed")]);
    let key = "retry-implement-0-1-r0";
    effect::once("r1", key, &json!({ "from": "" }), || effect::Eff::Unsure("cut".into()), |_| effect::Recon::NotHappened).unwrap();
    assert!(control::retry(&*f.eng, "r1", "implement", None).unwrap_err().msg.contains("not known"));
    assert_eq!(f.eng.count("retry:implement"), 0);
    assert!(effect::state("r1", "retry-implement-0-1-r1").unwrap().is_none());
    control::settle("r1", key, false).unwrap();
    control::retry(&*f.eng, "r1", "implement", None).unwrap();
    f.eng.says("r1", "failed", &[("implement", "failed")]);
    control::retry(&*f.eng, "r1", "implement", None).unwrap();
    assert_eq!(f.eng.count("retry:implement"), 1, "the same engine attempt returns its receipt");
    f.eng.runs.borrow_mut().get_mut("r1").unwrap().steps[0].stdout = "second-engine-attempt.out".into();
    control::retry(&*f.eng, "r1", "implement", None).unwrap();
    assert_eq!(f.eng.count("retry:implement"), 2, "new engine evidence permits another replay");
}
#[test]
fn settling_a_claim_while_its_owner_is_in_the_effect_is_refused() {
    let _f = started(json!({}));
    let out = effect::once("r1", "still-live", &json!({}), || {
        for happened in [false, true] {
            assert!(control::settle("r1", "still-live", happened).unwrap_err().msg.contains("still held"));
        }
        effect::Eff::Done(json!(true))
    }, |_| unreachable!()).unwrap();
    assert_eq!(out.done().unwrap(), json!(true));
}
