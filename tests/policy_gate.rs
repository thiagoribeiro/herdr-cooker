//! A gate is read again, never trusted: an invalid result, a protected test edited, a unit changed after the approval (also by a second
//! edit with the same `git status`, a commit, an output replaced) each close it with the reason, and a successor does not start.
use crate::common;
use common::step::*;
use common::*;
use serde_json::json;
use sw::exec::record::{Spec, Step};
use sw::exec::status::Status;
use sw::json::*;
use sw::policy::gate;

fn policy(protected: &[&str]) -> String {
    authorized(json!({ "schema_version": 1, "protected": protected, "max_retries": 1, "max_rounds": 2, "roles": {
        "impl": { "writes": true, "outputs": ["out.md"] }, "next": { "writes": true, "inputs": ["out.md"], "outputs": ["done.md"] }, "last": { "writes": true, "inputs": ["done.md"], "outputs": ["fin.md"] }, "review": { "writes": false, "outputs": ["review.md"] } } }))
}
fn spec_of(u: &sw::exec::record::Unit, role: &str, writes: bool, inputs: Vec<sw::exec::record::Entry>, outputs: &[&str]) -> Spec {
    Spec { role: role.into(), unit: u.clone(), writes, params: json!({}), inputs, outputs: outputs.iter().map(|s| s.to_string()).collect() }
}
/// The step's agent answers with `outcome`, its outputs and any `extra` files of the tree; what the step and its row are after the turn.
fn run(w: &World, s: &Step, outcome: &str, outs: &[(&str, &str)], extra: &[(&str, &str)]) -> (Step, Obj) {
    let mut a = answers(s, outcome, outs);
    for (k, v) in extra { a["files"][*k] = json!(v); }
    w.script(json!({ "worker": [a] }));
    let id = start(w, &s.at());
    let t = settle(&id);
    (now(&s.at()), t)
}
/// A world, its unit with a test and a source committed, and the first step approved.
fn approved() -> (World, Scoped, sw::exec::record::Unit, String, Step) {
    let w = world();
    let env = scoped_env(&w, &[("HERDR_COOKER_SANDBOX", "bwrap")]);
    let u = unit(&w, "u1");
    put(&u, "tests/t.txt", "ok\n"); put(&u, "src/a.txt", "one\n"); commit(&u, "base");
    let h = policy(&["tests"]);
    let a = planned_under(&h, "a", spec_of(&u, "impl", true, vec![], &["out.md"]));
    let (a, t) = run(&w, &a, "approved", &[("out.md", "# out\n")], &[]);
    assert_eq!((a.status, t.s("stage")), (Status::Completed, "done"), "{}", t.s("msg"));
    (w, env, u, h, a)
}
fn next_of(u: &sw::exec::record::Unit, h: &str, a: &Step) -> Step { planned_under(h, "b", spec_of(u, "next", true, a.outputs.clone(), &["done.md"])) }
fn refused_start(w: &World, s: &Step) -> String { sw::step::start::start(&w.root, &s.at(), "go").unwrap_err().msg }

#[test]
fn an_approved_step_is_sealed_and_its_successor_starts_and_ends_approved_too() {
    let (w, _e, u, h, a) = approved();
    assert!(gate::check(&a).is_ok() && sw::exec::seal::approval_of(&a.at()).unwrap().is_some());
    let b = next_of(&u, &h, &a);
    let (b, t) = run(&w, &b, "approved", &[("done.md", "done\n")], &[]);
    assert_eq!((b.status, t.s("stage")), (Status::Completed, "done"), "{}", t.s("msg"));
    assert!(gate::check(&b).is_ok(), "its inputs' producer is open too");
}
/// A unit of its own with a test and a source committed (a held step holds its unit).
fn tree(w: &World, id: &str) -> sw::exec::record::Unit { let u = unit(w, id); put(&u, "tests/t.txt", "ok\n"); put(&u, "src/a.txt", "one\n"); commit(&u, "base"); u }
#[test]
fn a_result_that_is_not_valid_holds_its_step_and_an_input_of_the_name_it_should_have_made_has_no_producer() {
    let w = world();
    let _e = scoped_env(&w, &[("HERDR_COOKER_SANDBOX", "bwrap")]);
    let u = tree(&w, "u1");
    let h = policy(&["tests"]);
    let a = planned_under(&h, "a", spec_of(&u, "impl", true, vec![], &["out.md"]));
    w.script(json!({ "worker": [{ "note": "Done." }] }));
    let id = start(&w, &a.at()); let t = settle(&id);
    assert_eq!((now(&a.at()).status, t.s("stage")), (Status::NeedsHuman, "asks"));
    let fake = sw::exec::record::Entry { name: "out.md".into(), sha: sw::exec::hash::of_value(&json!("made up")), size: 3 };
    let u2 = tree(&w, "u2");
    let b = planned_under(&h, "b", spec_of(&u2, "next", true, vec![fake], &["done.md"]));
    assert!(refused_start(&w, &b).contains("input `out.md`"), "{}", refused_start(&w, &b));
    assert_eq!(now(&b.at()).status, Status::Planned, "refused before the claim");
}
#[test]
fn a_protected_test_edited_by_the_agent_holds_the_step_though_its_result_is_fine_and_the_successor_does_not_start() {
    let w = world();
    let _e = scoped_env(&w, &[("HERDR_COOKER_SANDBOX", "bwrap")]);
    let (u, u2) = (tree(&w, "u1"), tree(&w, "u2"));
    let h = policy(&["tests"]);
    let c = planned_under(&h, "c", spec_of(&u, "impl", true, vec![], &["out.md"]));
    let (c, t) = run(&w, &c, "approved", &[("out.md", "# c\n")], &[("tests/t.txt", "weakened\n")]);
    assert_eq!(c.status, Status::NeedsHuman);
    assert!(t.s("msg").contains("protected file `tests/t.txt` changed"), "{}", t.s("msg"));
    assert!(sw::exec::finish::barrier(&c).is_err() && sw::exec::seal::approval_of(&c.at()).unwrap().is_none());
    let d = planned_under(&h, "d", spec_of(&u2, "next", true, c.outputs.clone(), &["done.md"]));
    assert!(refused_start(&w, &d).contains("not approved"), "{}", refused_start(&w, &d));
}
#[test]
fn a_step_that_commits_moves_head_and_is_held() {
    let w = world();
    let _e = scoped_env(&w, &[("HERDR_COOKER_SANDBOX", "bwrap")]);
    let u = tree(&w, "u1");
    let e = planned_under(&policy(&[]), "e", spec_of(&u, "impl", true, vec![], &["out.md"]));
    w.script(json!({ "worker": [answers(&e, "approved", &[("out.md", "x")])] }));
    let id = sw::step::start::start(&w.root, &e.at(), "go").unwrap().t("id");
    git(std::path::Path::new(&u.worktree), &["commit", "-q", "--allow-empty", "-m", "by the agent"]);
    let t = settle(&id);
    assert_eq!(now(&e.at()).status, Status::NeedsHuman, "{}", t.s("msg"));
    assert!(t.s("msg").contains("HEAD moved"), "{}", t.s("msg"));
}
#[test]
fn a_role_that_does_not_write_leaves_the_unit_as_it_found_it_or_its_step_is_held() {
    let w = world();
    let _e = scoped_env(&w, &[("HERDR_COOKER_SANDBOX", "bwrap")]);
    let u = unit(&w, "u1");
    put(&u, "src/a.txt", "one\n"); commit(&u, "base");
    let h = policy(&[]);
    let r = planned_under(&h, "r", spec_of(&u, "review", false, vec![], &["review.md"]));
    let (r, t) = run(&w, &r, "approved", &[("review.md", "fine\n")], &[("src/a.txt", "reviewer was here\n")]);
    assert_eq!(r.status, Status::NeedsHuman);
    assert!(t.s("msg").contains("files of the unit changed"), "{}", t.s("msg"));
    std::fs::write(std::path::Path::new(&u.worktree).join("src/a.txt"), "one\n").unwrap();
    let r2 = planned_under(&h, "r2", spec_of(&u, "review", false, vec![], &["review.md"]));
    let (r2, t) = run(&w, &r2, "approved", &[("review.md", "fine\n")], &[]);
    assert_eq!((r2.status, t.s("stage")), (Status::Completed, "done"), "{}", t.s("msg"));
}
#[test]
fn a_unit_edited_after_the_approval_closes_the_gate_for_the_successor_and_opens_again_when_put_back() {
    let (w, _e, u, h, a) = approved();
    let b = next_of(&u, &h, &a);
    let src = std::path::Path::new(&u.worktree).join("src/a.txt");
    std::fs::write(&src, "edited once\n").unwrap();
    assert!(refused_start(&w, &b).contains("the unit changed since step a was approved"), "{}", refused_start(&w, &b));
    std::fs::write(&src, "one\n").unwrap();
    assert!(gate::ready(&now(&b.at()), &sw::exec::policy::get(&h).unwrap().policy).is_ok(), "put back, it is open again");
}
#[test]
fn a_second_edit_of_a_file_already_dirty_has_the_same_status_and_is_another_unit_for_the_gate() {
    let w = world();
    let _e = scoped_env(&w, &[("HERDR_COOKER_SANDBOX", "bwrap")]);
    let u = tree(&w, "u1");
    let h = policy(&[]);
    let src = std::path::Path::new(&u.worktree).join("src/a.txt");
    std::fs::write(&src, "dirty\n").unwrap(); // a person's own change, there before the step
    let a = planned_under(&h, "a", spec_of(&u, "impl", true, vec![], &["out.md"]));
    let (a, t) = run(&w, &a, "approved", &[("out.md", "# a\n")], &[]);
    assert_eq!(a.status, Status::Completed, "{}", t.s("msg"));
    let status = git(std::path::Path::new(&u.worktree), &["status", "--porcelain"]);
    std::fs::write(&src, "dirty again\n").unwrap();
    assert_eq!(git(std::path::Path::new(&u.worktree), &["status", "--porcelain"]), status, "git cannot tell the two edits apart");
    let b = next_of(&u, &h, &a);
    assert!(refused_start(&w, &b).contains("the unit changed since step a was approved"), "{}", refused_start(&w, &b));
}
#[test]
fn an_output_replaced_a_protected_file_edited_or_a_commit_after_the_approval_closes_it_with_the_reason() {
    let (_w, _e, u, _h, a) = approved();
    let tree = std::path::Path::new(&u.worktree);
    // The published output is replaced on disk.
    let kept = a.at().artifacts().join(a.outputs[0].sha.strip_prefix("sha256:").unwrap());
    let mut perm = std::fs::metadata(&kept).unwrap().permissions(); perm.set_readonly(false); std::fs::set_permissions(&kept, perm).unwrap();
    let was = std::fs::read(&kept).unwrap();
    std::fs::write(&kept, "tampered").unwrap();
    assert!(gate::check(&a).unwrap_err().contains("out.md"), "{:?}", gate::check(&a));
    std::fs::write(&kept, was).unwrap();
    assert!(gate::check(&a).is_ok());
    // A protected test, edited by hand.
    std::fs::write(tree.join("tests/t.txt"), "weaker\n").unwrap();
    assert!(gate::check(&a).unwrap_err().contains("protected file `tests/t.txt` changed"), "{:?}", gate::check(&a));
    std::fs::write(tree.join("tests/t.txt"), "ok\n").unwrap();
    assert!(gate::check(&a).is_ok());
}
#[test]
fn a_manual_commit_after_the_approval_is_seen_as_a_change_of_the_unit() {
    let (w, _e, u, h, a) = approved();
    put(&u, "src/a.txt", "by hand\n");
    commit(&u, "by hand");
    // What follows an approved step says so too: not proceed, for an engine that would then meet the refusal.
    assert!(gate::check(&a).unwrap_err().contains("the unit changed since step a was approved"), "{:?}", gate::check(&a));
    assert!(matches!(sw::policy::decide::decide(&a), sw::policy::decide::Decision::Human(_)));
    let b = next_of(&u, &h, &a);
    assert!(refused_start(&w, &b).contains("unit changed since step a"), "{}", refused_start(&w, &b));
}
#[test]
fn a_chain_of_approved_steps_on_one_unit_is_read_once_by_the_gate_not_once_per_step() {
    let (w, _e, u, h, a) = approved();
    let b = next_of(&u, &h, &a);
    let (b, t) = run(&w, &b, "approved", &[("done.md", "# done\n")], &[]);
    assert_eq!(b.status, Status::Completed, "{}", t.s("msg"));
    let c = planned_under(&h, "c", spec_of(&u, "last", true, b.outputs.clone(), &["fin.md"]));
    let (c, t) = run(&w, &c, "approved", &[("fin.md", "# fin\n")], &[]);
    assert_eq!(c.status, Status::Completed, "{}", t.s("msg"));
    let before = sw::exec::seal::taken();
    assert!(gate::check(&c).is_ok());
    assert_eq!(sw::exec::seal::taken() - before, 1, "c, b and a stand on one unit: it is hashed once");
    // And to start a step that takes the last output: its producers and the step itself, one reading.
    let d = planned_under(&h, "d", spec_of(&u, "last", true, b.outputs.clone(), &["fin.md"]));
    let before = sw::exec::seal::taken();
    assert!(gate::ready(&d, &sw::exec::policy::get(&h).unwrap().policy).is_ok());
    assert_eq!(sw::exec::seal::taken() - before, 1);
}
