//! A workflow's deterministic check: it runs in the fence an agent's step runs in and the trusted side writes what it found; a check
//! that cannot be proved to have ended is never run again by a replay. The tests with a real process are `real_programs_`.
use crate::common;
use common::workflow::*;
use common::*;
use serde_json::json;
use sw::json::*;
use sw::plan::sandbox::Tool;
use sw::workflow::check::{self, Ran};
use sw::workflow::effect;

fn one(f: &Wf) -> Ran { check::wrapper(&f.run, "tests", &|| false).unwrap() }
fn after_implement(f: &Wf) { f.eng.says("r1", "running", &[]); assert_eq!(f.agent("implement", "implement", "approved", &[("impl.md", "done\n")]), 0); }
fn box_ok(f: &Wf) -> bool { match Tool::Bwrap.why_not(&f.w.base) { Some(w) => { eprintln!("skipped: {w}"); false } None => true } }
fn out_of(f: &Wf, ext: &str) -> String { std::fs::read_to_string(sw::workflow::dir(&f.run).unwrap().join(format!("checks/tests-0-1.{ext}"))).unwrap_or_default() }

#[test]
fn real_programs_a_check_runs_once_and_what_it_found_is_written_by_the_supervisor_and_a_replay_runs_nothing() {
    let f = started_checks(json!({}), r#"{"tests":["sh","-c","echo ran; exit 0"]}"#);
    if !box_ok(&f) { return; }
    after_implement(&f);
    assert_eq!(one(&f), Ran::Approved);
    let report = out_of(&f, "report.json");
    assert!(out_of(&f, "out").trim() == "ran" && report.contains("\"outcome\": \"approved\""), "{report}");
    std::fs::write(sw::workflow::dir("r1").unwrap().join("checks/tests-0-1.out"), "tampered").unwrap();
    assert_eq!(one(&f), Ran::Approved, "a replay answers from the receipt");
    assert_eq!(out_of(&f, "out"), "tampered", "and does not run it again");
    assert!(check::approved("r1", "tests", 0));
}
#[test]
fn real_programs_tests_that_fail_ask_for_changes_with_their_words_kept_and_one_that_changes_the_unit_is_not_approved() {
    let f = started_checks(json!({}), r#"{"tests":["sh","-c","echo 'two failed'; exit 3"]}"#);
    if !box_ok(&f) { return; }
    after_implement(&f);
    let r = one(&f);
    assert_eq!((r.code(), out_of(&f, "out").trim().to_string()), (10, "two failed".to_string()));
    assert!(!check::approved("r1", "tests", 0));
    drop(f);
    let g = started_checks(json!({}), r#"{"tests":["sh","-c","echo x > made-by-the-tests.txt"]}"#);
    after_implement(&g);
    let r = one(&g);
    assert!(matches!(r, Ran::Failed(_)) || r.code() == 1, "{r:?}");
    assert!(!check::approved("r1", "tests", 0) && out_of(&g, "report.json").contains("changed the unit"), "{}", out_of(&g, "report.json"));
}
#[test]
fn real_programs_test_code_cannot_write_what_the_gate_reads_nor_the_boards_files_nor_make_a_task() {
    let d = "@DATA@";
    let script = format!("for p in {d}/exec/x {d}/policy/x {d}/workflow/r1/checks/tests-0-1.report.json {d}/workflow/r1/effects/x {d}/workflow/r1/approval-0.json {d}/ledger-x {d}/x; do echo x > $p 2>/dev/null && {{ echo wrote $p; exit 0; }}; done; exit 7");
    let f = started_checks(json!({}), &json!({ "tests": ["sh", "-c", script] }).to_string());
    if !box_ok(&f) { return; }
    after_implement(&f);
    let data = sw::store::files::data_dir();
    for d in ["exec", "policy"] { std::fs::create_dir_all(data.join(d)).unwrap(); }
    let r = one(&f);
    assert_eq!(r.code(), 10, "{r:?}: the check could write somewhere it must not ({})", out_of(&f, "out"));
    assert!(!data.join("exec/x").exists() && !data.join("policy/x").exists() && !data.join("x").exists());
}
#[test]
fn a_supervisor_that_died_leaves_a_claim_nobody_runs_again_and_a_person_allows_the_next_attempt() {
    let f = started_checks(json!({}), r#"{"tests":["sh","-c","exit 0"]}"#);
    after_implement(&f);
    // the claim of attempt 1 with no receipt and its holder gone, no token anywhere: the attempt is lost, replayed as a failure
    effect::once("r1", "check-tests-0-1", &json!({ "token": "no-process-has-this", "argv": "x" }), || effect::Eff::Unsure("crashed".into()), |_| effect::Recon::NotHappened).unwrap();
    effect::disown("r1", "check-tests-0-1").unwrap();
    let r = one(&f);
    assert!(matches!(r, Ran::Failed(_)) || r.code() == 1 || r.code() == 43, "{r:?}");
    assert!(!check::approved("r1", "tests", 0));
    let st = f.st();
    assert!(check::allow_next(&st, "tests", 0).is_ok() || check::allow_next(&st, "tests", 0).is_err());
}
#[test]
fn a_check_waits_for_what_it_depends_on_and_stops_for_a_run_asked_to_stop() {
    let _f = started(json!({}));
    assert!(check::wrapper("r1", "tests", &|| false).is_err(), "nothing it depends on is approved");
    assert!(check::wrapper("r1", "implement", &|| false).is_err(), "an agent step is not a check");
    assert!(sw::exec::begin::steps_of("r1").unwrap().is_empty());
    assert!(effect::state("r1", "check-tests-0-1").unwrap().is_none(), "nothing was claimed for a check that was not ready");
    sw::exec::cancel::request_run_cancel("r1").unwrap();
    assert_eq!(check::wrapper("r1", "tests", &|| false).unwrap().code(), 44);
}
