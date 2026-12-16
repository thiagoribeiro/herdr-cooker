//! A workflow's deterministic check: it runs in the fence an agent's step runs in and the trusted side writes what it found; a check
//! that cannot be proved to have ended is never run again by a replay. The tests with a real process are `real_programs_`.
use crate::common;
use common::workflow::*;
use serde_json::json;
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
fn real_programs_the_shipped_check_accepts_the_exact_greeting() {
    let f = started_checks(json!({}), include_str!("../docs/examples/workflows/tdd/checks.json"));
    if !box_ok(&f) { return; }
    common::step::put(&f.unit(), "greeting.txt", "Hello, world!\n");
    after_implement(&f);
    assert_eq!(one(&f), Ran::Approved);
}
#[test]
fn real_programs_test_code_cannot_write_what_the_gate_reads_nor_the_boards_files_nor_make_a_task() {
    let d = "@DATA@";
    let script = format!(r#"
        for p in {d}/exec/x {d}/policy/x {d}/policy/.key {d}/workflow/r1/checks/tests-0-1.report.json \
            {d}/workflow/r1/effects/x {d}/workflow/r1/approval-0.json {d}/ledger-x {d}/tasks/proj/987654/task.json; do
            (echo x > "$p") 2>/dev/null && {{ echo "wrote $p"; exit 0; }}
        done
        test ! -s {d}/policy/.key && test ! -S "$HOME/../herdr.sock" && test ! -S "$HOME/../run/bus" ||
            {{ echo "read the key or reached a socket"; exit 0; }}
        test "$(cat a.txt)" = one && mkdir -p target && echo built > target/result || exit 0
        exit 7
    "#);
    let f = started_checks(json!({}), &json!({ "tests": ["sh", "-c", script] }).to_string());
    if !box_ok(&f) { return; }
    after_implement(&f);
    let data = sw::store::files::data_dir();
    let task = data.join("tasks/proj/987654/task.json");
    std::fs::create_dir_all(task.parent().unwrap()).unwrap();
    std::fs::write(f.w.root.join(".git/info/exclude"), "/target/\n").unwrap();

    let runtime = f.w.base.join("run");
    let _env = common::scoped_env(&f.w, &[("XDG_RUNTIME_DIR", runtime.to_str().unwrap())]);
    std::fs::create_dir_all(&runtime).unwrap();
    let _bus = std::os::unix::net::UnixListener::bind(runtime.join("bus")).unwrap();
    let r = one(&f);
    assert_eq!(r, Ran::ChangesRequired, "the probe failed: {}", out_of(&f, "out"));
    assert!(!data.join("exec/x").exists() && !data.join("policy/x").exists() && !task.exists());
    assert!(sw::exec::policy::get(&f.policy).is_ok(), "the authorization still verifies");
    let result = std::path::Path::new(&f.unit().worktree).join("target/result");
    assert_eq!(std::fs::read_to_string(result).unwrap(), "built\n");
}
#[test]
#[cfg(target_os = "linux")]
fn a_supervisor_that_died_leaves_a_claim_nobody_runs_again_and_a_person_allows_the_next_attempt() {
    let f = started_checks(json!({}), r#"{"tests":["sh","-c","exit 0"]}"#);
    after_implement(&f);
    // the claim of attempt 1 with no receipt and its holder gone, no token anywhere: the attempt is lost, replayed as a failure
    effect::once("r1", "check-tests-0-1", &json!({ "token": "no-process-has-this", "argv": "x" }), || effect::Eff::Unsure("crashed".into()), |_| effect::Recon::NotHappened).unwrap();
    effect::disown("r1", "check-tests-0-1").unwrap();
    let procfs = f.w.base.join("proc");
    let probe = |path: &std::path::Path| {
        sw::leftovers::procs::TEST_PROC_ROOT.with(|root| {
            root.replace(Some(path.to_path_buf()));
            let result = one(&f);
            root.replace(None);
            result
        })
    };
    let unknown = probe(&procfs);
    assert!(matches!(&unknown, Ran::Unknown(why) if why.contains("incomplete /proc census")), "{unknown:?}");
    assert!(check::allow_next(&f.st(), "tests", 0).is_err(), "an incomplete census cannot authorize a retry");
    std::fs::create_dir(&procfs).unwrap();
    let r = probe(&procfs);
    assert!(matches!(&r, Ran::Failed(why) if why.starts_with("lost:")), "{r:?}");
    assert_eq!(r.code(), 1);
    assert_eq!(one(&f), r, "replay returns the lost receipt");
    assert_eq!(check::attempt("r1", "tests", 0).unwrap(), 1, "replay did not open another attempt");
    let st = f.st();
    assert_eq!(check::allow_next(&st, "tests", 0).unwrap(), 2);
    assert_eq!(check::attempt("r1", "tests", 0).unwrap(), 2);
    assert!(check::allow_next(&st, "tests", 0).is_err(), "another retry needs an attempt 2 result");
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
