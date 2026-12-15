//! What counts as a step's result: only its own attempt's, well formed, with every declared output. Anything else, a
//! question to a person, a repeated hook or a late turn end, never completes it nor ends it twice.
use crate::common;
use common::step::*;
use common::*;
use serde_json::json;
use sw::exec::begin::next_attempt;
use sw::exec::finish::barrier;
use sw::exec::finish::{finish, End};
use sw::exec::status::{Proof, ProofKind, Status};
use sw::json::*;
use sw::runner::Guard;

/// A step whose agent answers with `body` as its result (or as `answers` builds it from the step), and what it is after its turn.
fn after(files: impl Fn(&sw::exec::record::Step) -> serde_json::Value, outputs: &[&str]) -> (sw::exec::record::Step, Obj) {
    let w = world();
    let u = unit(&w, "u1");
    let s = planned(&u, "plan", outputs);
    w.script(json!({ "worker": [files(&s)] }));
    let id = start(&w, &s.at());
    let t = settle(&id);
    (now(&s.at()), t)
}
/// An attempt whose agent stopped and was found gone: failed, with the proof, so another attempt may be made.
fn lost(r: &sw::exec::ids::Ref) { finish(r, End { status: Status::Failed, outcome: None, proof: Some(Proof::new(ProofKind::SessionGone, "test")), usage: None }).unwrap(); }
/// A turn end that comes late: a runner of the row's own, as the finish line's, handing the end to the step.
fn late_end(id: &str) {
    let t = sw::runner::claim(id, "pipeline", |_| {}).unwrap().unwrap();
    let mut g = Guard::new(id);
    g.expect(&t, &[]);
    sw::step::end::end(&mut g, "late").unwrap();
    sw::runner::release(id, false);
}
fn holds(s: &sw::exec::record::Step, t: &Obj, why: &str) {
    assert_eq!(s.status, Status::NeedsHuman, "{}", t.s("msg"));
    assert!(s.outcome.is_none() && barrier(s).is_err());
    assert_eq!((t.s("stage"), t.s("kind")), ("asks", "question"));
    assert!(t.s("msg").contains(why), "{}", t.s("msg"));
}

#[test]
fn no_result_a_malformed_one_or_one_of_another_attempt_never_completes_a_step() {
    // Nothing written at all: a turn that ended is not a result.
    let (s, t) = after(|_| json!({ "note": "Done." }), &[]);
    holds(&s, &t, "No valid result");
    // Not JSON, an unknown outcome, an unknown field, and no outcome.
    for body in ["not json", r#"{"outcome":"approved"}"#] {
        let (s, t) = after(|s| answers_with(s, body, &[]), &[]);
        holds(&s, &t, "No valid result");
    }
    let (s, t) = after(|s| { let mut e = envelope(s, "maybe"); e["outcome"] = json!("maybe"); answers_with(s, &e.to_string(), &[]) }, &[]);
    holds(&s, &t, "No valid result");
    let (s, t) = after(|s| { let mut e = envelope(s, "approved"); e["extra"] = json!(1); answers_with(s, &e.to_string(), &[]) }, &[]);
    holds(&s, &t, "No valid result");
    // Of another attempt, run, step or identity: each field of the envelope is compared.
    for (k, v) in [("attempt", json!(2)), ("run_id", json!("r2")), ("step_id", json!("other")), ("iteration", json!(3)), ("identity_hash", json!("sha256:0")), ("schema_version", json!(2))] {
        let (s, t) = after(|s| { let mut e = envelope(s, "approved"); e[k] = v.clone(); answers_with(s, &e.to_string(), &[]) }, &[]);
        holds(&s, &t, "not this attempt's");
    }
}

#[test]
fn an_output_not_written_is_no_end_and_one_the_step_does_not_declare_is_never_published() {
    let (s, t) = after(|s| answers(s, "approved", &[("other.md", "x")]), &["plan.md"]);
    holds(&s, &t, "No valid result");
    assert!(s.outputs.is_empty());
    let (s, _) = after(|s| answers(s, "approved", &[("plan.md", "a"), ("other.md", "x")]), &["plan.md"]);
    assert_eq!((s.status, s.outputs.iter().map(|e| e.name.as_str()).collect::<Vec<_>>()), (Status::Completed, vec!["plan.md"]));
}

#[test]
fn the_result_of_an_earlier_attempt_left_in_the_unit_counts_for_nothing_in_the_next_one() {
    let w = world();
    let u = unit(&w, "u1");
    let s1 = planned(&u, "plan", &["plan.md"]);
    // The first attempt wrote its result and outputs and its agent stopped without anyone ending the step.
    w.script(json!({ "worker": [{ "note": "Unsure.\nShall I go on?", "files": answers(&s1, "approved", &[("plan.md", "old")])["files"].clone() }] }));
    let id1 = start(&w, &s1.at());
    settle(&id1);
    lost(&s1.at());
    let first = now(&s1.at());
    assert_eq!(first.status, Status::Failed);
    // The second attempt of the same step (made once the first is over) leaves nothing, and finds the old files in the unit.
    let s2 = next_attempt(&s1.at()).unwrap();
    w.script(json!({ "worker": [{ "note": "Done." }] }));
    let id2 = start(&w, &s2.at());
    let t = settle(&id2);
    holds(&now(&s2.at()), &t, "No valid result");
    assert!(std::fs::read_to_string(format!("{}/{}/plan.md", u.worktree, sw::step::result::dir(&s1.at()))).unwrap() == "old");
    assert_eq!(now(&s1.at()).rev, first.rev, "the first attempt is not touched");
}

#[test]
fn a_question_to_a_person_waits_and_the_answer_then_a_valid_result_completes_it() {
    let w = world();
    let u = unit(&w, "u1");
    let s = planned(&u, "plan", &["plan.md"]);
    w.script(json!({ "worker": [{ "note": "I need to know.\nWhich database shall I plan for?" }, answers(&s, "approved", &[("plan.md", "sqlite")])] }));
    let id = start(&w, &s.at());
    let t = settle(&id);
    assert_eq!((t.s("stage"), t.s("kind")), ("asks", "question"), "{}", t.at("failure"));
    let asked = now(&s.at());
    assert_eq!((asked.status, asked.outcome), (Status::NeedsHuman, None));
    assert!(barrier(&asked).is_err());
    sw::actions::talk::tell(&id, "SQLite.", false).unwrap();
    let t = settle(&id);
    let done = now(&s.at());
    assert_eq!((done.status, t.s("stage"), done.session.as_deref()), (Status::Completed, "done", Some(id.as_str())), "{}", t.s("msg"));
    assert!(barrier(&done).is_ok());
}

#[test]
fn a_repeated_hook_a_second_finish_and_a_late_turn_end_end_it_once() {
    let w = world();
    let u = unit(&w, "u1");
    let s = planned(&u, "plan", &["plan.md"]);
    w.script(json!({ "worker": [answers(&s, "approved", &[("plan.md", "x")])] }));
    let id = start(&w, &s.at());
    let t = settle(&id);
    let done = now(&s.at());
    assert_eq!(done.status, Status::Completed);
    let pane = t.at("link").t("pane");
    on_pane(&w, &pane); on_pane(&w, &pane);
    sw::finish::turn_ended::finish_job(&id, true);
    sw::finish::pipeline::pipeline_job(&id);
    late_end(&id);
    settle(&id);
    assert_eq!(now(&s.at()), done, "the record is as it was after the first end");
    assert_eq!(task(&id).s("stage"), "done");
    assert_eq!(starts(&w).len(), 1);
}

#[test]
fn a_late_turn_end_of_an_earlier_attempt_s_row_changes_nothing_of_the_next() {
    let w = world();
    let u = unit(&w, "u1");
    let s1 = planned(&u, "plan", &[]);
    w.script(json!({ "worker": [{ "status": "working" }] }));
    let id1 = start(&w, &s1.at());
    settle(&id1);
    lost(&s1.at());
    let s2 = next_attempt(&s1.at()).unwrap();
    w.script(json!({ "worker": [{ "status": "working" }] }));
    let id2 = start(&w, &s2.at());
    settle(&id2);
    let before = now(&s2.at());
    assert_eq!((before.status, before.session.as_deref()), (Status::Running, Some(id2.as_str())));
    late_end(&id1);
    sw::step::settle::settle(&id1);
    assert_eq!(now(&s2.at()), before);
    assert_ne!(id1, id2);
}
