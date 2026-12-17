//! What a person decides at the human step: approving writes down what was approved before the engine is answered and `verify` reads
//! it again; a push-back or a fix is the contract's next round (bounded, once however often asked); reject stops the run and keeps why.
use crate::common;
use common::workflow::*;
use common::step::put;
use serde_json::json;
use sw::json::*;
use sw::workflow::{decide, project, rounds};

fn state(f: &Wf) -> String { let (st, dag) = project::load(&f.run).unwrap(); project::project(&st, &dag, &*f.eng).unwrap().s("state").to_string() }
fn at_human(f: &Wf) { f.eng.says("r1", "running", &[]); f.to_human("approved"); f.eng.says("r1", "waiting", &[("human", "waiting")]); }

#[test]
fn approve_keeps_the_evidence_then_answers_the_engine_once_and_verify_passes_only_while_it_still_holds() {
    let f = started(json!({}));
    at_human(&f);
    assert_eq!(state(&f), "waiting_human");
    assert!(decide::verify("r1").unwrap().is_err(), "nothing approved yet");
    decide::approve(&*f.eng, "r1", None).unwrap();
    decide::approve(&*f.eng, "r1", None).unwrap();
    assert_eq!(f.eng.count("complete:human"), 1, "asked twice, the engine is answered once");
    let file = sw::workflow::dir("r1").unwrap().join("approval-0.json");
    assert!(file.exists());
    assert!(decide::verify("r1").unwrap().is_ok());
    // the unit changed after the approval: it no longer holds
    put(&f.unit(), "late.txt", "changed after review\n");
    assert!(decide::verify("r1").unwrap().is_err(), "a tree changed after the review");
}
#[test]
fn a_workflow_with_different_human_and_verify_names_can_succeed() {
    let dag = DAG.replace("name: human", "name: approval")
        .replace("id: human", "id: approval")
        .replace("depends: [human]", "depends: [approval]")
        .replace("name: verify", "name: final")
        .replace(r#"workflow verify "$COOKER_RUN" verify"#, r#"workflow verify "$COOKER_RUN" final"#);
    let f = start_with(&dag, json!({}), r#"{"tests":["true"]}"#);
    f.to_human("approved");
    f.eng.says("r1", "waiting", &[("approval", "waiting")]);
    decide::approve(&*f.eng, "r1", None).unwrap();
    assert_eq!(f.eng.count("complete:approval"), 1);
    assert!(decide::verify("r1").unwrap().is_ok());
    f.eng.says("r1", "succeeded", &[("approval", "succeeded"), ("final", "succeeded")]);
    assert_eq!(state(&f), "succeeded");
    let approval = sw::workflow::dir("r1").unwrap().join("approval-0.json");
    std::fs::remove_file(&approval).unwrap();
    assert_eq!(state(&f), "unknown", "Dagu's success cannot stand without the approval");
    std::fs::write(approval, b"invalid JSON").unwrap();
    assert_eq!(state(&f), "unknown", "an unreadable approval is also unproved");
}
#[test]
fn approve_needs_a_run_that_waits_for_a_person_and_every_step_of_the_round_approved() {
    let f = started(json!({}));
    f.eng.says("r1", "running", &[]);
    let e = decide::approve(&*f.eng, "r1", None).unwrap_err();
    assert!(e.msg.contains("waiting for a person"), "{}", e.msg);
    assert_eq!(f.eng.count("complete"), 0);
    f.agent("implement", "implement", "approved", &[("impl.md", "done\n")]);
    f.eng.says("r1", "waiting", &[("human", "waiting")]);
    let e = decide::approve(&*f.eng, "r1", None).err().unwrap().msg;
    assert!(!e.is_empty() && f.eng.count("complete") == 0, "{e}");
}
#[test]
fn a_push_back_makes_the_next_round_with_the_words_as_input_once_and_inside_max_rounds() {
    let f = started(json!({ "max_rounds": 1 }));
    at_human(&f);
    let words = f.w.base.join("words.md");
    std::fs::write(&words, "Greet in Portuguese.\n").unwrap();
    // the engine did not take it the first time: the round is made (once), and asking again asks the engine, which takes it
    *f.eng.refuse.borrow_mut() = Some("socket closed".into());
    assert!(decide::push_back(&*f.eng, "r1", &words, None).is_err());
    *f.eng.refuse.borrow_mut() = None;
    assert_eq!((f.eng.count("push_back"), rounds::current("r1", "implement").unwrap()), (0, 1));
    decide::push_back(&*f.eng, "r1", &words, None).unwrap();
    assert!(decide::push_back(&*f.eng, "r1", &words, None).is_err(), "the run is going again: no decision is for it");
    assert_eq!((f.eng.count("push_back"), sw::exec::begin::steps_of("r1").unwrap().iter().filter(|s| s.step_id == "implement").count()), (1, 2));
    let s = sw::workflow::step::current("r1", "implement").unwrap().unwrap();
    assert!(s.spec.inputs.iter().any(|e| e.name == "feedback.md") && s.spec.params["pushback"] == json!(1), "{:?}", s.spec);
}
#[test]
fn a_push_back_past_max_rounds_makes_nothing_and_asks_nothing() {
    let f = started(json!({ "max_rounds": 0 }));
    at_human(&f);
    let words = f.w.base.join("words.md");
    std::fs::write(&words, "again\n").unwrap();
    assert!(decide::push_back(&*f.eng, "r1", &words, None).err().unwrap().msg.contains("max_rounds"));
    assert_eq!((f.eng.count("push_back"), rounds::current("r1", "implement").unwrap()), (0, 0));
}
#[test]
fn reject_stops_the_run_and_keeps_that_it_was_a_no() {
    let f = started(json!({}));
    at_human(&f);
    decide::reject(&*f.eng, "r1", None).unwrap();
    assert!(sw::workflow::dir("r1").unwrap().join("rejected.json").exists() && sw::exec::cancel::run_cancelled("r1"));
    f.eng.says("r1", "aborted", &[]);
    assert_eq!(state(&f), "rejected");
    assert!(decide::approve(&*f.eng, "r1", None).is_err());
}
#[test]
fn a_review_that_asked_for_changes_is_fixed_into_a_next_round_and_the_engine_reruns_from_the_first_step_once() {
    let f = started(json!({}));
    f.eng.says("r1", "running", &[]);
    f.to_human("changes_required");
    f.eng.says("r1", "failed", &[("review", "failed")]);
    *f.eng.refuse.borrow_mut() = Some("socket closed".into());
    assert!(decide::fix(&*f.eng, "r1", None).is_err());
    *f.eng.refuse.borrow_mut() = None;
    assert_eq!((f.eng.count("retry:implement"), rounds::current("r1", "implement").unwrap()), (0, 1), "the round is made once, before the engine is asked");
    decide::fix(&*f.eng, "r1", None).unwrap();
    assert_eq!((f.eng.count("retry:implement"), sw::exec::begin::steps_of("r1").unwrap().iter().filter(|s| s.step_id == "implement").count()), (1, 2));
    let review = sw::workflow::rounds::root_of("r1", "review", 0).unwrap().unwrap();
    let path = review.at().artifacts().join(sw::exec::hash::hex_of(&review.outputs[0].sha).unwrap());
    assert_round_prompt(&f, "review.md", &path);
    // a run that asked for nothing is not fixed
    drop(f);
    let g = started(json!({}));
    g.eng.says("r1", "running", &[]);
    assert!(decide::fix(&*g.eng, "r1", None).is_err());
    drop(g);
}
#[test]
fn failed_tests_ask_for_a_fix_and_carry_the_check_report_into_the_next_round() {
    let f = started(json!({}));
    assert_eq!(f.agent("implement", "implement", "approved", &[("impl.md", "done\n")]), 0);
    f.checked("tests", false);
    f.eng.says("r1", "failed", &[("tests", "failed")]);
    assert_eq!(state(&f), "changes_required");
    decide::fix(&*f.eng, "r1", None).unwrap();
    assert_eq!(f.eng.count("retry:implement"), 1);
    let next = sw::workflow::step::current("r1", "implement").unwrap().unwrap();
    let report = sw::workflow::check::report("r1", "tests", 0).unwrap().unwrap();
    assert_eq!(next.iteration, 1);
    assert!(next.spec.inputs.contains(&report.entry));
    assert_round_prompt(&f, "tests-report.json", &report.path);
}
fn assert_round_prompt(f: &Wf, name: &str, path: &Path) {
    let s = f.made("implement", "implement");
    assert_eq!(s.iteration, 1);
    let polls = std::cell::Cell::new(0);
    let ask = || {
        polls.set(polls.get() + 1);
        if polls.get() == 1 { sw::step::drive::Ask::Go } else { sw::step::drive::Ask::Detach }
    };
    sw::clock::set(Some(sw::clock::now()));
    let launched = sw::workflow::step::run("r1", "implement", "implement", &ask).unwrap().unwrap().step;
    let row = sw::exec::mark::row_for(&launched.at(), &launched).unwrap();
    let item = format!("- {name}: {}", path.display());
    assert!(row.s("description").contains(&item), "{}", row.s("description"));
}
#[test]
fn nothing_is_decided_under_a_revoked_policy() {
    let f = started(json!({}));
    at_human(&f);
    sw::exec::policy::revoke(&f.policy).unwrap();
    let words = f.w.base.join("words.md");
    std::fs::write(&words, "again\n").unwrap();
    assert!(decide::push_back(&*f.eng, "r1", &words, None).is_err());
    assert_eq!(f.eng.count("push_back"), 0);
}
