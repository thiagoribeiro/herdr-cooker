//! The execution contract's records: hashes, schema version, corrupt files, identity (same asks give the same record,
//! other inputs are refused), names, the table of statuses and the rule that an outcome is only for `completed`.
use crate::common;
use common::exec::*;
use common::*;
use serde_json::json;
use sw::exec::begin::{begin_step, create_run, latest};
use sw::exec::finish::{finish, End};
use sw::exec::hash::{canon, of_reader, of_value};
use sw::exec::ids::Key;
use sw::exec::record::{self, Entry, Named};
use sw::exec::status::{Outcome, Status};

#[test]
fn sha256_of_a_known_value_and_a_canonical_form_that_ignores_key_order() {
    assert_eq!(of_reader(&mut &b"abc"[..]).unwrap(), "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    let (mut a, mut b) = (String::new(), String::new());
    canon(&json!({ "b": [1, { "y": 1, "x": "q" }], "a": null }), &mut |p| a.push_str(p));
    canon(&json!({ "a": null, "b": [1, { "x": "q", "y": 1 }] }), &mut |p| b.push_str(p));
    assert_eq!(a, r#"{"a":null,"b":[1,{"x":"q","y":1}]}"#);
    assert_eq!(a, b);
    assert_eq!(of_value(&json!({ "a": 1, "b": 2 })), of_value(&json!({ "b": 2, "a": 1 })));
}
#[test]
fn names_that_could_leave_the_folder_are_refused() {
    let _w = world();
    for bad in ["", ".", "..", ".x", "a/b", "a b", "../x", &"x".repeat(65)] {
        assert!(Key::new(bad, "s", 0).is_err() && Key::new("r", bad, 0).is_err(), "{bad:?}");
    }
    assert!(Key::new("run-1.a_b", "step.2", 3).is_ok());
}
#[test]
fn a_record_of_another_schema_a_missing_version_an_unknown_field_or_a_cut_file_is_an_error_and_never_new() {
    let _w = world();
    let s = planned("a", "u", true, &[]);
    let file = s.at().file();
    let good = std::fs::read_to_string(&file).unwrap();
    let edit = |f: &dyn Fn(&mut serde_json::Value)| { let mut v: serde_json::Value = serde_json::from_str(&good).unwrap(); f(&mut v); std::fs::write(&file, v.to_string()).unwrap(); };
    edit(&|v| { v["schema_version"] = json!(2); });
    assert!(record::step(&s.at()).unwrap_err().msg.contains("newer Cooker"));
    edit(&|v| { v.as_object_mut().unwrap().remove("schema_version"); });
    assert!(record::step(&s.at()).unwrap_err().msg.contains("schema_version"));
    edit(&|v| { v["schema_version"] = json!("1"); });
    assert!(record::step(&s.at()).is_err());
    edit(&|v| { v["surprise"] = json!(1); });
    assert!(record::step(&s.at()).unwrap_err().msg.contains("does not fit"));
    edit(&|v| { v["status"] = json!("done"); });
    assert!(record::step(&s.at()).is_err());
    std::fs::write(&file, &good[..good.len() / 2]).unwrap();
    assert!(record::step(&s.at()).unwrap_err().msg.contains("corrupt"));
    // Asking for the step again is not a new step, and nothing was made beside it.
    assert!(begin_step(&key("a"), spec("u", true, &[])).is_err() && latest(&key("a")).is_err());
    assert_eq!(std::fs::read_dir(file.parent().unwrap().parent().unwrap()).unwrap().count(), 1);
    std::fs::write(&file, &good).unwrap();
    assert_eq!(begin_step(&key("a"), spec("u", true, &[])).unwrap(), s);
}
#[test]
fn the_same_identity_gives_the_same_record_and_any_other_input_is_refused() {
    let _w = world();
    let first = planned("a", "u", true, &["out"]);
    let bytes = std::fs::read(first.at().file()).unwrap();
    assert_eq!(begin_step(&key("a"), spec("u", true, &["out"])).unwrap(), first);
    assert_eq!(std::fs::read(first.at().file()).unwrap(), bytes, "asking again writes nothing");
    let with = |f: &dyn Fn(&mut sw::exec::record::Spec)| { let mut s = spec("u", true, &["out"]); f(&mut s); begin_step(&key("a"), s) };
    for (what, r) in [
        ("role", with(&|s| s.role = "reviewer".into())), ("writes", with(&|s| s.writes = false)), ("params", with(&|s| s.params = json!({ "k": 2 }))),
        ("branch", with(&|s| s.unit.branch = "other".into())), ("unit", with(&|s| s.unit.id = "v".into())), ("outputs", with(&|s| s.outputs = vec!["x".into()])),
        ("inputs", with(&|s| s.inputs = vec![Entry { name: "i".into(), sha: sha("i"), size: 1 }])),
    ] { assert!(r.unwrap_err().msg.contains("other inputs"), "{what}"); }
    // The run's own references are part of it too: another workflow, prompt, policy or commit is another run.
    let other = |f: &dyn Fn(&mut sw::exec::record::Refs)| { let mut r = refs(); f(&mut r); create_run("r1", r) };
    assert!(other(&|r| r.workflow.hash = sha("w2")).is_err() && other(&|r| r.prompts[0].hash = sha("p2")).is_err());
    assert!(other(&|r| r.policy_hash = sha("p2")).is_err() && other(&|r| r.base_commit = "def".into()).is_err());
    assert!(other(&|r| r.prompts.reverse()).is_ok(), "the order of the prompts is not an identity");
    // Another iteration is another step; a step of the same unit must name the same branch and worktree.
    assert!(begin_step(&Key::new("r1", "a", 1).unwrap(), spec("u", true, &["out"])).is_ok());
    let mut clash = spec("u", true, &[]); clash.unit.worktree = "/elsewhere".into();
    assert!(begin_step(&key("b"), clash).unwrap_err().msg.contains("clashes"));
    // Two ids may not name one branch or one worktree (a trailing slash is the same place), or two writers share a tree.
    let mut same_branch = spec("v", true, &[]); same_branch.unit.worktree = "/wt/v".into(); same_branch.unit.branch = "work/u".into();
    let mut same_tree = spec("w", true, &[]); same_tree.unit.branch = "work/w".into(); same_tree.unit.worktree = "/wt/u/".into();
    assert!(begin_step(&key("c"), same_branch).is_err() && begin_step(&key("d"), same_tree).is_err());
    assert!(begin_step(&key("e"), spec("x", true, &[])).is_ok());
    // What is not identity changes freely: the step asked for again is the step as it is.
    sw::exec::launch::launch(&first.at(), || Ok("s".into())).unwrap();
    assert_eq!(begin_step(&key("a"), spec("u", true, &["out"])).unwrap().status, Status::Running);
    assert!(create_run("r2", sw::exec::record::Refs { policy_hash: "nope".into(), ..refs() }).is_err());
    assert!(create_run("r3", sw::exec::record::Refs { workflow: Named { name: "w".into(), hash: sha("w") }, base_commit: " ".into(), ..refs() }).is_err());
}
#[test]
fn the_status_table_allows_exactly_these_moves() {
    let _w = world();
    use Status::*;
    let all = [Planned, Launching, Running, NeedsHuman, Unknown, Completed, Failed, Cancelled, TimedOut];
    let allowed = |from: Status| -> Vec<Status> { match from {
        Planned => vec![Launching, Failed, Cancelled], Launching => vec![Running, Unknown, Failed, TimedOut, Cancelled],
        Running => vec![Completed, Failed, TimedOut, NeedsHuman, Unknown, Cancelled], NeedsHuman => vec![Running, Completed, Failed, TimedOut, Unknown, Cancelled],
        Unknown => vec![Running, Completed, Failed, TimedOut, Cancelled], _ => vec![] } };
    let base = planned("a", "u", true, &[]);
    for from in all { for to in all {
        let mut s = base.clone(); s.status = from;
        assert_eq!(s.go(to).is_ok(), allowed(from).contains(&to), "{from:?} -> {to:?}");
    } }
    assert!(all.iter().filter(|s| s.terminal()).eq([Completed, Failed, Cancelled, TimedOut].iter()));
}
#[test]
fn an_outcome_belongs_to_completed_alone_and_completed_always_has_one() {
    let _w = world();
    let r = running("a", "u", true, &[]);
    let end = |status, outcome| End { status, outcome, proof: None, usage: None };
    assert!(finish(&r, end(Status::Completed, None)).is_err());
    assert!(finish(&r, end(Status::Failed, Some(Outcome::Approved))).is_err());
    assert!(finish(&r, end(Status::NeedsHuman, Some(Outcome::Approved))).is_err());
    assert!(finish(&r, end(Status::Cancelled, None)).is_err());
    let s = finish(&r, end(Status::Completed, Some(Outcome::ChangesRequired))).unwrap();
    // Technically done is not approved: the status says it ended, the outcome says what it concluded.
    assert_eq!((s.status, s.outcome), (Status::Completed, Some(Outcome::ChangesRequired)));
    assert!(finish(&r, end(Status::Failed, None)).is_err(), "an ended attempt does not end again");
}
