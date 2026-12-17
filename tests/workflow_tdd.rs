//! The reference TDD workflow is two catalog entries, `tdd-spec` (spec, tests, RED) and `tdd-impl` (implement on the committed base): both
//! validate, their policies fit them, every input a role names is something the workflow makes, and the RED check says yes only to a
//! failure with the reason the tests named.
use crate::common;
use common::*;
use serde_json::Value;
use std::path::Path;
use sw::workflow::catalog::{self, Origin};
use sw::workflow::yaml::Kind;

const SPEC: &str = "docs/examples/workflows/tdd-spec";
const IMPL: &str = "docs/examples/workflows/tdd-impl";
fn here(p: &str) -> std::path::PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join(p) }
fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let (f, t) = (e.path(), to.join(e.file_name()));
        if f.is_dir() { copy(&f, &t) } else { std::fs::copy(&f, &t).unwrap(); }
    }
}
fn policy(name: &str) -> sw::exec::policy::Policy { sw::exec::policy::Policy::parse(&std::fs::read_to_string(here(&format!("docs/examples/workflows/{name}-policy.json"))).unwrap()).unwrap() }

#[test]
fn both_entries_validate_and_their_policies_fit_and_every_role_input_is_made_by_the_workflow() {
    let w = world();
    for (dir, name) in [(SPEC, "tdd-spec"), (IMPL, "tdd-impl")] {
        copy(&here(dir), &catalog::folder(Origin::Global, &w.root).join(name));
        let e = catalog::load(Origin::Global, &w.root, name).unwrap();
        let p = policy(name);
        sw::workflow::start::fit(&e, &p).unwrap();
        let checks: Vec<&str> = e.dag.steps.iter().filter(|s| s.kind == Kind::Check).map(|s| s.name.as_str()).collect();
        let outputs: Vec<&String> = p.roles.values().flat_map(|r| &r.outputs).collect();
        for (role, r) in &p.roles {
            for i in &r.inputs {
                let made = ["intent.md", "feedback.md"].contains(&i.as_str()) || checks.iter().any(|c| *i == format!("{c}-report.json")) || outputs.contains(&i);
                assert!(made, "{name}: role {role} reads `{i}`, which nothing makes");
            }
        }
        let named: Vec<&str> = e.checks.iter().map(|(c, _)| c.as_str()).collect();
        assert!(named.iter().all(|c| checks.contains(c)) && checks.iter().all(|c| named.contains(c)), "{name}: checks.json and the DAG name the same checks");
    }
    let caps: Vec<u64> = ["tdd-spec", "tdd-impl"].iter().map(|n| policy(n).max_tokens.unwrap()).collect();
    assert_eq!(caps, [2_500_000, 6_000_000], "the pair's budget is the sum of the two runs' caps: {}", caps.iter().sum::<u64>());
    assert!(policy("tdd-impl").protected_base && !policy("tdd-spec").protected_base, "only the run on the committed base holds its tests to it");
}
/// The `red` check of a catalog entry, run in `dir` as the supervisor would (argv, no shell of ours): its exit code and words.
fn red(entry: &str, dir: &Path) -> (i32, String) {
    let checks: Value = serde_json::from_str(&std::fs::read_to_string(here(&format!("{entry}/checks.json"))).unwrap()).unwrap();
    let argv: Vec<&str> = checks["red"].as_array().unwrap().iter().map(|a| a.as_str().unwrap()).collect();
    let out = std::process::Command::new(argv[0]).args(&argv[1..]).current_dir(dir).env("LC_ALL", "C").output().unwrap();
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned())
}
fn acceptance(dir: &Path, run: &str, expect: &str) {
    std::fs::create_dir_all(dir.join("acceptance")).unwrap();
    std::fs::write(dir.join("acceptance/run.sh"), run).unwrap();
    std::fs::write(dir.join("acceptance/red-expect.txt"), expect).unwrap();
}

#[test]
fn real_programs_red_passes_only_a_failure_for_the_reason_the_tests_named() {
    let w = world();
    let d = w.base.join("tree");
    std::fs::create_dir_all(&d).unwrap();
    assert_eq!(red(SPEC, &d).0, 1, "no tests at all is no RED");
    for (what, run, want) in [
        ("fails as named", "echo '--- FAIL: TestAcceptance_zero_width'; exit 1", 0),
        ("passes", "echo ok; exit 0", 1),
        ("fails for another reason", "echo 'undefined: Strip'; exit 2", 1),
    ] {
        acceptance(&d, run, "--- FAIL: TestAcceptance");
        let (code, said) = red(SPEC, &d);
        assert_eq!(code, want, "{what}: {said}");
    }
}
#[test]
fn real_programs_red_of_the_implementation_run_reads_head_where_the_tests_are_committed_not_the_tree() {
    let w = world();
    let d = w.base.join("repo");
    std::fs::create_dir_all(&d).unwrap();
    git(&d, &["init", "-q", "-b", "main"]);
    acceptance(&d, "echo '--- FAIL: TestAcceptance_x'; exit 1", "--- FAIL: TestAcceptance");
    git(&d, &["add", "-A"]); git(&d, &["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-qm", "base"]);
    assert_eq!(red(IMPL, &d).0, 0, "RED on the base");
    // an implementation in the tree (the tests now pass there) does not change what the base was
    std::fs::write(d.join("acceptance/run.sh"), "echo ok; exit 0").unwrap();
    assert_eq!(red(IMPL, &d).0, 0, "the base commit is still RED in a later round");
    assert_eq!(std::fs::read_to_string(d.join("acceptance/run.sh")).unwrap(), "echo ok; exit 0", "the check left the tree alone");
}

#[test]
fn real_programs_red_of_the_specification_run_judges_the_tests_its_own_run_wrote_not_an_older_base() {
    let w = world();
    let d = w.base.join("older");
    std::fs::create_dir_all(&d).unwrap();
    git(&d, &["init", "-q", "-b", "main"]);
    acceptance(&d, "echo '--- FAIL: TestAcceptance_old'; exit 1", "--- FAIL: TestAcceptance");
    git(&d, &["add", "-A"]); git(&d, &["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-qm", "an earlier base"]);
    // this run's tests, in the tree only: they pass, so there is no RED, whatever HEAD holds
    acceptance(&d, "echo ok; exit 0", "--- FAIL: TestAcceptance");
    let (code, said) = red(SPEC, &d);
    assert_eq!(code, 1, "{said}");
    assert!(!said.contains("TestAcceptance_old"), "the committed tests were not run: {said}");
}
