//! A policy with `protected_base` holds the protected files to the run's base commit, not to the last thing seen: an edit that stays is
//! refused at the first step too, an edit put back is harmless, a commit that changes a test, another run's evidence and a run made on
//! another base all fail, and a check refuses before it runs. The mount that stops the writing itself is `policy_fence`.
use crate::common;
use common::step::*;
use common::*;
use serde_json::json;
use std::path::Path;
use sw::exec::seal::protected_of;
use sw::exec::begin::{begin_step, create_run};
use sw::exec::record::{Refs, Unit};
use sw::json::Js;
use sw::exec::finish::{finish, End};
use sw::exec::launch::claim_launch;
use sw::exec::seal;
use sw::exec::status::{Proof, ProofKind, Status};
use sw::policy::{decide::apply, gate};

fn differs(t: &Path, p: &[String], base: &str) -> sw::err::Res<Option<String>> { sw::exec::at_base::differs(t, p, &protected_of(t, p)?, base) }
const OFF: &str = "is not what the base commit has";
fn p(protected: &[&str]) -> Vec<String> { protected.iter().map(|s| s.to_string()).collect() }
/// A unit with its acceptance test committed (and a `.gitignore` for `*.log`): the base commit.
fn based(w: &World, id: &str) -> (Unit, String) {
    let u = unit(w, id);
    put(&u, "tests/t.txt", "ok\n"); put(&u, "src/a.txt", "one\n"); put(&u, ".gitignore", "*.log\n"); commit(&u, "base");
    let h = head(&u);
    (u, h)
}
fn policy(base: bool) -> String {
    policy_of(json!({ "impl": { "writes": true, "outputs": ["out.md"] }, "next": { "writes": true, "inputs": ["out.md"], "outputs": ["done.md"] } }),
        json!({ "protected": ["tests"], "protected_base": base, "max_retries": 1, "max_rounds": 2 }))
}
/// Run `run` on `base`, and its step `name` of `role` on the unit.
fn step_of(run: &str, h: &str, base: &str, u: &Unit, name: &str, role: &str, inputs: Vec<sw::exec::record::Entry>, out: &str) -> sw::exec::record::Step {
    create_run(run, Refs { base_commit: base.into(), ..common::exec::refs_with(h) }).unwrap();
    begin_step(&sw::exec::ids::Key::new(run, name, 0).unwrap(), spec_of(u, role, true, inputs, &[out])).unwrap()
}
fn tree(u: &Unit) -> &Path { Path::new(&u.worktree) }
fn refused(w: &World, s: &sw::exec::record::Step) -> String { sw::step::start::start(&w.root, &s.at(), "go").unwrap_err().msg }

#[test]
fn every_kind_of_difference_from_the_base_commit_is_seen_and_a_restored_file_is_the_base_again() {
    let w = world();
    let (u, base) = based(&w, "u1");
    let (t, prot) = (tree(&u), p(&["tests"]));
    assert_eq!(differs(t, &prot, &base).unwrap(), None);
    let file = t.join("tests/t.txt");
    for (what, make, undo) in [
        ("an edit", Box::new(|| std::fs::write(&file, "weaker\n").unwrap()) as Box<dyn Fn()>, Box::new(|| std::fs::write(&file, "ok\n").unwrap()) as Box<dyn Fn()>),
        ("a new file", Box::new(|| put(&u, "tests/n.txt", "x")), Box::new(|| std::fs::remove_file(t.join("tests/n.txt")).unwrap())),
        ("a new file git ignores", Box::new(|| put(&u, "tests/n.log", "x")), Box::new(|| std::fs::remove_file(t.join("tests/n.log")).unwrap())),
        ("a delete", Box::new(|| std::fs::remove_file(&file).unwrap()), Box::new(|| std::fs::write(&file, "ok\n").unwrap())),
        ("an exec bit", Box::new(|| std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap()), Box::new(|| std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap())),
        ("a link where the file was", Box::new(|| { std::fs::remove_file(&file).unwrap(); std::os::unix::fs::symlink("../src/a.txt", &file).unwrap() }), Box::new(|| { std::fs::remove_file(&file).unwrap(); std::fs::write(&file, "ok\n").unwrap() })),
    ] {
        make();
        let why = differs(t, &prot, &base).unwrap().unwrap_or_default();
        assert!(why.contains("protected file `tests/") && why.ends_with(OFF), "{what}: {why}");
        undo();
        assert_eq!(differs(t, &prot, &base).unwrap(), None, "{what}, put back, is the base again");
    }
    // a commit that edits the test moves HEAD, not the reference
    put(&u, "tests/t.txt", "weaker\n"); commit(&u, "weaker");
    assert!(differs(t, &prot, &base).unwrap().is_some() && differs(t, &prot, &head(&u)).unwrap().is_none());
    assert!(differs(t, &prot, "not-a-commit").is_err(), "a reference that cannot be read fails closed");
}
#[test]
fn an_edit_that_stays_is_refused_before_the_first_step_and_at_every_gate_and_an_edit_put_back_is_not() {
    let w = world();
    let (u, base) = based(&w, "u1");
    let h = policy(true);
    let a = step_of("r1", &h, &base, &u, "a", "impl", vec![], "out.md");
    let on = sw::exec::policy::get(&h).unwrap().launchable().unwrap();
    assert!(gate::ready(&a, &on).is_ok());
    put(&u, "tests/t.txt", "weaker\n");
    let why = gate::ready(&a, &on).unwrap_err();
    assert!(why.ends_with(OFF), "no approval is needed for the reference: {why}");
    assert!(refused(&w, &a).contains(OFF), "{}", refused(&w, &a));
    assert_eq!(now(&a.at()).status, sw::exec::status::Status::Planned, "refused before the claim");
    let off = sw::exec::policy::Policy { protected_base: false, ..on.clone() };
    assert!(gate::ready(&a, &off).is_ok(), "without the flag only the last approval is the reference (as before)");
    put(&u, "tests/t.txt", "ok\n");
    assert!(gate::ready(&a, &on).is_ok(), "put back, it is the base");
    put(&u, "tests/t.txt", "weaker\n"); commit(&u, "weaker");
    assert!(gate::ready(&a, &on).unwrap_err().ends_with(OFF), "a manual commit does not change the reference");
}
#[test]
fn a_run_on_another_base_takes_no_evidence_of_the_first_and_the_reference_cannot_be_swapped() {
    let w = world();
    let (u, b1) = based(&w, "u1");
    let h = policy(true);
    let a = step_of("r1", &h, &b1, &u, "a", "impl", vec![], "out.md");
    w.script(json!({ "worker": [answers(&a, "approved", &[("out.md", "# out\n")])] }));
    let id = start(&w, &a.at());
    assert_eq!(settle(&id).s("stage"), "done");
    let a = now(&a.at());
    assert!(gate::check(&a).is_ok());
    // The approved base changed by a person: a new commit, so a new run.
    put(&u, "tests/t.txt", "stricter\n"); commit(&u, "stricter");
    assert!(gate::check(&a).unwrap_err().ends_with(OFF), "the first run's gate is closed for good");
    let b2 = head(&u);
    assert!(create_run("r1", Refs { base_commit: b2.clone(), ..common::exec::refs_with(&h) }).is_err(), "the run's reference is not swapped by asking again");
    let b = step_of("r2", &h, &b2, &u, "b", "next", a.outputs.clone(), "done.md");
    assert!(refused(&w, &b).contains("input `out.md`"), "the first run's output is not an input of the second: {}", refused(&w, &b));
}
#[test]
fn a_check_refuses_to_run_on_protected_files_that_are_not_the_base() {
    let f = common::workflow::started_checks(json!({ "protected": ["a.txt"], "protected_base": true }), r#"{"tests":["sh","-c","exit 0"]}"#);
    assert_eq!(f.agent("implement", "implement", "approved", &[("impl.md", "done\n")]), 0);
    let tree = std::path::PathBuf::from(f.unit().worktree);
    std::fs::write(tree.join("a.txt"), "weaker\n").unwrap();
    let e = sw::workflow::check::wrapper(&f.run, "tests", &|| false).unwrap_err();
    assert!(e.msg.ends_with(OFF), "{}", e.msg);
    std::fs::write(tree.join("a.txt"), "one\n").unwrap();
    let again = sw::workflow::check::wrapper(&f.run, "tests", &|| false);
    assert!(!matches!(&again, Err(e) if e.msg.ends_with(OFF)), "put back, it is past the reference: {again:?}");
}
#[test]
fn a_retry_is_another_start_and_meets_the_same_reference() {
    let w = world();
    let (u, base) = based(&w, "u1");
    let h = policy(true);
    let a = step_of("r1", &h, &base, &u, "a", "impl", vec![], "out.md");
    let r = a.at();
    seal::baseline(&r, || seal::take(tree(&u), &["tests".to_string()], "r1")).unwrap();
    claim_launch(&r).unwrap();
    finish(&r, End { status: Status::Failed, outcome: None, proof: Some(Proof::new(ProofKind::NeverStarted, "test")), usage: None }).unwrap();
    let again = apply(&now(&r), None).unwrap().1.expect("the retry the policy allows");
    assert_eq!(again.attempt, 2);
    put(&u, "tests/t.txt", "weaker\n");
    assert!(refused(&w, &now(&again)).contains(OFF), "attempt 2 is held to the base commit like attempt 1");
}
#[test]
fn a_clean_checkout_under_eol_rules_is_the_base_commit() {
    let w = world();
    let u = unit(&w, "u1");
    put(&u, ".gitattributes", "* text eol=crlf\n"); commit(&u, "attributes");
    put(&u, "tests/t.txt", "one\r\ntwo\r\n"); commit(&u, "base");
    let base = head(&u);
    let prot = p(&["tests"]);
    assert_eq!(differs(tree(&u), &prot, &base).unwrap(), None, "the disk holds CRLF, the commit LF: git calls that clean");
    put(&u, "tests/t.txt", "one\r\nweaker\r\n");
    assert!(differs(tree(&u), &prot, &base).unwrap().is_some(), "an edit is still one");
}
#[test]
fn a_blob_committed_with_crlf_is_still_the_base_under_autocrlf() {
    let w = world();
    let u = unit(&w, "u1");
    put(&u, "tests/t.txt", "one\r\ntwo\r\n"); commit(&u, "base");
    let base = head(&u);
    git(tree(&u), &["config", "core.autocrlf", "true"]);
    let prot = p(&["tests"]);
    assert_eq!(differs(tree(&u), &prot, &base).unwrap(), None, "git status calls this clean");
    put(&u, "tests/t.txt", "one\r\nweaker\r\n");
    assert!(differs(tree(&u), &prot, &base).unwrap().is_some());
}
