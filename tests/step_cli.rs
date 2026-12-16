//! `agent run|status|cancel`: a request is followed to its result and printed as one versioned JSON with a code that tells the
//! technical end from the semantic one; asked again, or after the wrapper was lost, it finds the same session and prompts
//! nothing twice; letting go of the wrapper is not a cancel.
use crate::common;
use common::step::*;
use common::*;
use serde_json::json;
use sw::exec::ids::Ref;
use sw::exec::status::Status;
use sw::json::*;
use sw::step::drive::{tick, wait, Ask, Job};
use sw::step::request::{begin, find, read, Request};
use sw::step::report;

fn request(w: &World, u: &sw::exec::record::Unit, step: &str, outputs: &[&str]) -> Request {
    let f = w.base.join(format!("{step}.json"));
    std::fs::write(&f, json!({ "run_id": "r1", "step_id": step, "refs": serde_json::to_value(common::exec::refs()).unwrap(), "spec": serde_json::to_value(spec(u, outputs)).unwrap(), "prompt": "Do the step." }).to_string()).unwrap();
    read(&f).unwrap()
}
/// Waits as `agent run` does, the board's jobs running meanwhile.
fn follow(w: &World, q: &Request, at: &Ref) -> sw::step::cancel::Settled {
    sw::clock::set(Some(sw::clock::now()));
    sw::clock::meanwhile(|| { sw::runner::drain_jobs(&|job, id, extra| { sw::jobs::run_job(job, id, extra); flush(); }); });
    wait(&Job { repo: &w.root, at: at.clone(), prompt: q.prompt.clone(), timeout_ms: None }, &|| Ask::Go).unwrap()
}

#[test]
fn a_run_ends_in_one_json_and_a_code_and_asked_again_it_gives_the_same_session_and_prompts_nothing() {
    let w = world();
    let u = unit(&w, "u1");
    let q = request(&w, &u, "plan", &["plan.md"]);
    let at = begin(&q).unwrap();
    w.script(json!({ "worker": [answers(&now(&at), "approved", &[("plan.md", "# Plan\n")])] }));
    let d = follow(&w, &q, &at);
    let j = report::json(&d);
    assert_eq!((report::exit_code(&d.step), j.s("status"), j.s("outcome"), j.i("schema_version"), j.at("intervention").is_null()), (0, "completed", "approved", 1, true), "{j}");
    assert_eq!((j.arr("artifacts").to_vec(), j.s("run_id"), j.i("attempt")), (vec![json!("plan.md")], "r1", 1));
    let session = j.t("session_id");
    assert!(session.starts_with("proj/"), "the session is the row's");
    // The same request again: the same record, no row, no program, no prompt.
    let again = begin(&q).unwrap();
    assert_eq!(again, at);
    let d2 = follow(&w, &q, &again);
    assert_eq!((report::json(&d2), starts(&w).len(), rows_of(&at)), (j, 1, 1));
    assert_eq!(prompts(&w, task(&session).at("link").s("pane")).len(), 0, "its pane is closed at its end");
    // Another request for the same names with other asks is refused, and `status` finds the attempt by its names.
    let mut other = request(&w, &u, "plan", &[]);
    other.prompt = "x".into();
    assert!(begin(&other).is_err());
    assert_eq!(find("r1", "plan", 0, None).unwrap(), at);
    assert!(find("r1", "nope", 0, None).is_err());
}

#[test]
fn done_is_not_approved_and_an_agent_with_no_result_asks_a_person_with_its_reason() {
    let w = world();
    let u = unit(&w, "u1");
    let q = request(&w, &u, "review", &[]);
    let at = begin(&q).unwrap();
    w.script(json!({ "worker": [answers(&now(&at), "changes_required", &[])] }));
    let d = follow(&w, &q, &at);
    assert_eq!((report::exit_code(&d.step), report::json(&d).s("outcome").to_string()), (10, "changes_required".to_string()));
    let q = request(&w, &u, "again", &[]);
    let at = begin(&q).unwrap();
    w.script(json!({ "worker": [json!({ "note": "I think I am done." })] }));
    let d = follow(&w, &q, &at);
    let j = report::json(&d);
    assert_eq!((report::exit_code(&d.step), now(&at).status, j.s("status")), (42, Status::NeedsHuman, "needs_human"), "{j}");
    assert!(j.at("intervention").t("why").contains("waits for a person"), "{j}");
}

#[test]
fn a_wrapper_lost_before_or_after_the_launch_leaves_one_row_one_agent_one_prompt() {
    let w = world();
    let u = unit(&w, "u1");
    let q = request(&w, &u, "plan", &[]);
    let at = begin(&q).unwrap();
    w.script(json!({ "worker": [answers(&now(&at), "approved", &[])] }));
    let job = Job { repo: &w.root, at: at.clone(), prompt: q.prompt.clone(), timeout_ms: None };
    // The wrapper launches, and dies before anything runs: its row waits for its job.
    assert_eq!((tick(&job).unwrap().step.status, rows_of(&at), pending()), (Status::Launching, 1, 1));
    let d = follow(&w, &q, &at); // another wrapper finds it
    assert_eq!((d.step.status, starts(&w).len(), rows_of(&at)), (Status::Completed, 1, 1));
    // One that works: let go of, not cancelled; the next run finds the same session.
    let (r2, id) = working(&w, "b", &unit(&w, "u2"));
    let rev = now(&r2).rev;
    let d = wait(&Job { at: r2.clone(), ..job }, &|| Ask::Detach).unwrap();
    assert_eq!((d.step.rev, report::exit_code(&d.step), d.step.cancel), (rev, 45, sw::exec::status::Cancel::None));
    assert_eq!((now(&r2).session.clone(), starts(&w).len()), (Some(id), 2));
}

#[test]
fn a_request_that_is_not_one_is_refused_with_code_2_and_nothing_is_done() {
    let _w = world();
    let s = |v: &[&str]| sw::cli::main(v.iter().map(|s| s.to_string()).collect());
    assert_eq!(s(&["agent", "run"]), 2);
    assert_eq!(s(&["agent", "run", "--request", "/nowhere/request.json"]), 2);
    assert_eq!(s(&["agent", "status", "--run", "r1", "--step", "none"]), 2);
    assert_eq!(s(&["agent", "frobnicate"]), 2);
}

#[test]
fn an_attempt_or_iteration_that_does_not_read_is_refused_and_never_reaches_another_attempt() {
    let w = world();
    let u = unit(&w, "u1");
    let s = planned(&u, "a", &[]);
    let (run, step) = (s.run_id.clone(), s.step_id.clone());
    let main = |v: &[&str]| sw::cli::main(v.iter().map(|s| s.to_string()).collect());
    for bad in [["--attempt", "x"], ["--iteration", "2x"], ["--attempt", "-1"]] {
        let argv: Vec<&str> = ["agent", "cancel", "--run", &run, "--step", &step].into_iter().chain(bad).collect();
        assert_eq!(main(&argv), 2, "{bad:?}");
    }
    assert_eq!((now(&s.at()).status, now(&s.at()).cancel), (Status::Planned, sw::exec::status::Cancel::None), "nothing was cancelled");
    assert_eq!(main(&["agent", "cancel", "--run", &run, "--step", &step, "--attempt", "1"]), 44, "the one it names is the one it cancels");
}
