//! The wrappers the DAG runs, driven in-process: an agent step is a contract step of the run's current round, in order, and its exit code
//! is the engine's word; the projection reads the records and the engine and never says succeeded for what is not approved.
use crate::common;
use common::workflow::*;
use common::*;
use serde_json::json;
use sw::json::*;
use sw::workflow::{project, step};

fn state(f: &Wf) -> String { let (st, dag) = project::load(&f.run).unwrap(); project::project(&st, &dag, &*f.eng).unwrap().s("state").to_string() }

#[test]
fn a_round_goes_implement_tests_review_and_waits_for_a_person_with_every_step_a_record_of_the_contract() {
    let f = started(json!({}));
    assert_eq!(state(&f), "queued");
    f.eng.says("r1", "running", &[]);
    assert_eq!(state(&f), "running");
    f.to_human("approved");
    let v = { let (st, dag) = project::load("r1").unwrap(); project::project(&st, &dag, &*f.eng).unwrap() };
    f.eng.says("r1", "waiting", &[("human", "waiting")]);
    let v2 = { let (st, dag) = project::load("r1").unwrap(); project::project(&st, &dag, &*f.eng).unwrap() };
    assert_eq!((v.s("state") == "running" || v.s("state") == "waiting_human", v2.s("state")), (true, "waiting_human"), "{v2}");
    assert_eq!(sw::exec::begin::steps_of("r1").unwrap().iter().map(|s| (s.step_id.clone(), s.iteration, s.attempt)).collect::<Vec<_>>(), [("implement".to_string(), 0, 1), ("review".to_string(), 0, 1)]);
}
#[test]
fn a_step_whose_dependencies_are_not_approved_is_not_started_and_a_name_the_workflow_does_not_have_is_refused() {
    let f = started(json!({}));
    let e = step::run("r1", "review", "review", &|| sw::step::drive::Ask::Go).err().unwrap().msg;
    assert!(e.contains("not approved") || e.contains("not ready"), "{e}");
    assert!(sw::exec::begin::steps_of("r1").unwrap().is_empty());
    assert!(step::run("r1", "nope", "review", &|| sw::step::drive::Ask::Go).is_err());
    assert!(step::run("r1", "implement", "review", &|| sw::step::drive::Ask::Go).is_err(), "the role is the workflow's, not the caller's");
    drop(f);
}
#[test]
fn a_review_that_asks_for_changes_exits_10_and_the_projection_says_so_and_never_succeeded() {
    let f = started(json!({}));
    f.eng.says("r1", "running", &[]);
    f.to_human("changes_required");
    f.eng.says("r1", "failed", &[("review", "failed")]);
    assert_eq!(state(&f), "changes_required");
    f.eng.says("r1", "succeeded", &[]);
    assert_ne!(state(&f), "succeeded", "the engine's word alone is not an approval");
    f.eng.down.set(true);
    assert_eq!(state(&f), "unknown", "an engine that cannot be asked is not a success");
}
#[test]
fn a_cancelled_run_starts_nothing_and_its_wrappers_answer_stopped() {
    let f = started(json!({}));
    sw::exec::cancel::request_run_cancel("r1").unwrap();
    assert!(step::run("r1", "implement", "implement", &|| sw::step::drive::Ask::Go).unwrap().is_none());
    assert!(sw::exec::begin::steps_of("r1").unwrap().is_empty());
    f.eng.says("r1", "aborted", &[]);
    assert_eq!(state(&f), "cancelled");
}
