//! What may follow an attempt: a technical failure with a proof may be tried again (or on the policy's next agent when the program refused
//! its model) inside its limit; a push-back starts another round of a step; everything else waits for a person or stops, and only `apply`
//! makes an attempt, once however many times an engine asks.
use crate::common;
use common::step::*;
use common::*;
use serde_json::{json, Value};
use sw::json::*;
use sw::exec::finish::{finish, End};
use sw::exec::ids::Ref;
use sw::exec::launch::claim_launch;
use sw::exec::record::{Spec, Step};
use sw::exec::seal;
use sw::exec::status::{Proof, ProofKind, Status};
use sw::policy::decide::{apply, decide, Decision};

fn policy(extra: Value) -> String {
    let mut p = json!({ "schema_version": 1, "max_retries": 1, "max_rounds": 1, "roles": {
        "work": { "writes": true, "inputs": ["review.md"], "outputs": ["work.md"] }, "check": { "writes": true, "outputs": ["review.md"] } } });
    for (k, v) in extra.as_object().unwrap() { p[k] = v.clone(); }
    authorized(p)
}
fn spec_of(u: &sw::exec::record::Unit, role: &str, outputs: &[&str]) -> Spec { Spec { role: role.into(), unit: u.clone(), writes: true, params: json!({}), inputs: vec![], outputs: outputs.iter().map(|s| s.to_string()).collect() } }
/// A claimed attempt with its baseline, ended `failed` with `proof` (None: no proof that its work stopped).
fn failed(s: &Step, proof: Option<ProofKind>) -> Step {
    let r = s.at();
    seal::baseline(&r, || seal::take(std::path::Path::new(&s.spec.unit.worktree), &[], &s.run_id)).unwrap();
    claim_launch(&r).unwrap();
    finish(&r, End { status: Status::Failed, outcome: None, proof: proof.map(|k| Proof::new(k, "test")), usage: None }).unwrap()
}
fn setup() -> (World, sw::exec::record::Unit, String) {
    let w = world();
    let u = unit(&w, "u1");
    put(&u, "a.txt", "a\n"); commit(&u, "base");
    (w, u, policy(json!({})))
}

#[test]
fn a_technical_failure_with_a_proof_is_tried_again_once_inside_its_limit_and_an_engine_asking_twice_makes_one_attempt() {
    let (_w, u, h) = setup();
    let a = failed(&planned_under(&h, "a", spec_of(&u, "work", &[])), Some(ProofKind::NeverStarted));
    assert_eq!(decide(&a), Decision::Retry);
    let (d, next) = apply(&a, None).unwrap();
    assert_eq!((d, next.as_ref().map(|r| r.attempt)), (Decision::Retry, Some(2)));
    let (_, again) = apply(&a, None).unwrap();
    assert_eq!(again, next, "the same ask finds the attempt it made");
    assert_eq!(sw::exec::begin::steps_of("r1").unwrap().len(), 2);
    // Attempt 2 failing too: the policy's one retry is used.
    let b = failed(&now(&next.unwrap()), Some(ProofKind::SessionGone));
    assert!(matches!(decide(&b), Decision::Stop(w) if w.contains("max_retries")), "{:?}", decide(&b));
}
#[test]
fn nothing_else_is_decided_for_a_person_a_cancel_no_proof_an_unknown_or_a_changed_unit() {
    let (_w, u, h) = setup();
    // No proof that its work stopped: a new attempt could run beside it.
    let a = failed(&planned_under(&h, "a", spec_of(&u, "work", &[])), None);
    assert!(matches!(decide(&a), Decision::Human(w) if w.contains("not proved")));
    assert!(apply(&a, None).unwrap().1.is_none());
    // A cancel is a person's word.
    let (u_b, u_c, u_d) = (unit(&_w, "u2"), unit(&_w, "u3"), unit(&_w, "u4"));
    for x in [&u_b, &u_c, &u_d] { put(x, "a.txt", "a\n"); commit(x, "base"); }
    let b = failed(&planned_under(&h, "b", spec_of(&u_b, "work", &[])), Some(ProofKind::CancelConfirmed));
    assert!(matches!(decide(&b), Decision::Human(_)));
    // Not finished, waiting for a person: no decision of its own.
    let c = planned_under(&h, "c", spec_of(&u_c, "work", &[]));
    assert!(matches!(decide(&c), Decision::Human(w) if w.contains("not finished")));
    // The failed attempt left the unit changed: restore it first.
    let d = planned_under(&h, "d", spec_of(&u_d, "work", &[]));
    seal::baseline(&d.at(), || seal::take(std::path::Path::new(&u_d.worktree), &[], "r1")).unwrap();
    put(&u_d, "a.txt", "left behind\n");
    claim_launch(&d.at()).unwrap();
    let d = finish(&d.at(), End { status: Status::Failed, outcome: None, proof: Some(Proof::new(ProofKind::NeverStarted, "t")), usage: None }).unwrap();
    assert!(matches!(decide(&d), Decision::Human(w) if w.contains("left the unit changed")), "{:?}", decide(&d));
}
#[test]
fn the_next_agent_is_used_only_when_the_program_refused_its_model_and_the_policy_names_one() {
    let (w, u, _) = setup();
    let h = policy(json!({ "roles": { "work": { "writes": true, "agents": ["claude/opus", "claude/sonnet"] }, "check": { "writes": true } }, "max_retries": 2 }));
    let s = planned_under(&h, "a", spec_of(&u, "work", &[]));
    seal::baseline(&s.at(), || seal::take(std::path::Path::new(&u.worktree), &[], "r1")).unwrap();
    let c = claim_launch(&s.at()).unwrap();
    let row = sw::step::start::make_row(&w.root, &s, &c, "go").unwrap();
    let a = finish(&s.at(), End { status: Status::Failed, outcome: None, proof: Some(Proof::new(ProofKind::NeverStarted, "t")), usage: None }).unwrap();
    // The agent would change, and its program did not refuse a model: a person decides.
    assert!(matches!(decide(&a), Decision::Human(w) if w.contains("did not refuse")), "{:?}", decide(&a));
    sw::store::tasks::update(row.s("id"), |t| { t.put("agent", "claude"); t.put("failure", json!("The model `claude-opus-9` does not exist")); Ok(sw::store::tasks::Change::Write) }).unwrap();
    assert_eq!(decide(&a), Decision::Fallback("claude/sonnet".into()));
    let (_, next) = apply(&a, None).unwrap();
    assert_eq!(sw::policy::launch::agent_for(&sw::policy::of_step(&now(&next.unwrap())).unwrap().1, 2), Some("claude/sonnet"));
}
#[test]
fn a_push_back_starts_another_round_of_a_step_with_the_review_as_input_inside_its_limit() {
    let w = world();
    let _e = scoped_env(&w, &[("HERDR_COOKER_SANDBOX", "bwrap")]);
    let u = unit(&w, "u1");
    put(&u, "a.txt", "a\n"); commit(&u, "base");
    let h = policy(json!({}));
    let work = planned_under(&h, "work", spec_of(&u, "work", &["work.md"]));
    w.script(json!({ "worker": [answers(&work, "approved", &[("work.md", "v1\n")])] }));
    settle(&start(&w, &work.at()));
    let check = planned_under(&h, "check", spec_of(&u, "check", &["review.md"]));
    w.script(json!({ "worker": [answers(&check, "changes_required", &[("review.md", "fix the edge case\n")])] }));
    settle(&start(&w, &check.at()));
    let check = now(&check.at());
    assert_eq!((check.status, check.outcome), (Status::Completed, Some(sw::exec::status::Outcome::ChangesRequired)));
    assert_eq!(decide(&check), Decision::Fix);
    assert!(apply(&check, None).unwrap_err().msg.contains("--redo"));
    let (_, next) = apply(&check, Some("work")).unwrap();
    let next = now(&next.unwrap());
    assert_eq!((next.step_id.as_str(), next.iteration, next.spec.inputs.iter().map(|e| e.name.as_str()).collect::<Vec<_>>()), ("work", 1, vec!["review.md"]));
    assert_eq!(apply(&check, Some("work")).unwrap().1.map(|r| r.key.iteration), Some(1), "asked again, the same round");
    // The round starts on the review, though the review itself is not an approval: its outputs verify.
    let (_, t) = (0, { w.script(json!({ "worker": [answers(&next, "approved", &[("work.md", "v2\n")])] })); settle(&start(&w, &next.at())) });
    assert_eq!(now(&next.at()).status, Status::Completed, "{}", t.s("msg"));
    // Under a policy with no round to spare, the same push-back stops.
    let u2 = unit(&w, "u2");
    put(&u2, "a.txt", "a\n"); commit(&u2, "base");
    let h0 = policy(json!({ "max_rounds": 0 }));
    let c2 = planned_in("r2", &h0, "check", spec_of(&u2, "check", &["review.md"]));
    w.script(json!({ "worker": [answers(&c2, "changes_required", &[("review.md", "no\n")])] }));
    settle(&start(&w, &c2.at()));
    assert!(matches!(decide(&now(&c2.at())), Decision::Stop(w) if w.contains("max_rounds")));
}
#[test]
fn the_command_says_what_follows_in_its_exit_code_and_makes_nothing_without_apply() {
    let (_w, u, h) = setup();
    let a = failed(&planned_under(&h, "a", spec_of(&u, "work", &[])), Some(ProofKind::NeverStarted));
    let run = |extra: &[&str]| {
        let mut v = vec!["agent", "decide", "--run", "r1", "--step", "a"]; v.extend(extra);
        sw::cli::agent_decide::main(&sw::cli::flags::parse(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>()))
    };
    assert_eq!(run(&[]), 20);
    assert_eq!(sw::exec::begin::steps_of("r1").unwrap().len(), 1, "saying makes nothing");
    assert_eq!(run(&["--apply"]), 20);
    assert_eq!(sw::exec::begin::steps_of("r1").unwrap().len(), 2);
    assert_eq!(run(&["--attempt", "1", "--apply"]), 20);
    assert_eq!(sw::exec::begin::steps_of("r1").unwrap().len(), 2, "an engine asking for the same attempt again adds none");
    assert_eq!(run(&["--step", "missing"]), 2);
    let _ = a;
}
