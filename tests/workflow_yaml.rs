//! The part of Dagu's YAML a workflow may use: every key of every level is on a list, a command is the exact one its kind has,
//! and the file the engine reads is rendered from what was read, never the author's text.
use crate::common;
use common::workflow::DAG;
use sw::workflow::yaml::{Dag, Kind};

fn refused(src: &str) -> String { Dag::parse(src).err().unwrap_or_else(|| panic!("accepted:\n{src}")).msg }
fn with(old: &str, new: &str) -> String { assert!(DAG.contains(old), "{old}"); DAG.replace(old, new) }

#[test]
fn the_minimal_workflow_is_read_and_its_commands_are_the_ones_its_kinds_have() {
    let d = Dag::parse(DAG).unwrap();
    assert_eq!(d.steps.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["implement", "tests", "review", "human", "verify"]);
    assert_eq!((d.root(), d.steps[0].kind.clone(), d.steps[1].kind.clone()), ("implement", Kind::Agent("implement".into()), Kind::Check));
    assert_eq!(sw::workflow::yaml::command_of(&d.steps[2]).unwrap(), "\"$COOKER_BIN\" workflow step \"$COOKER_RUN\" review --role review");
}
#[test]
fn a_key_that_is_not_on_the_list_is_refused_wherever_it_is() {
    for (what, src) in [
        ("env", with("name: tdd\n", "name: tdd\nenv: [A=b]\n")), ("params", with("name: tdd\n", "name: tdd\nparams: x\n")), ("handler_on", with("name: tdd\n", "name: tdd\nhandler_on: {exit: {command: x}}\n")),
        ("retry_policy", with("    depends: [implement]\n", "    depends: [implement]\n    retry_policy: {limit: 3}\n")), ("timeout_sec", with("    depends: [tests]\n", "    depends: [tests]\n    timeout_sec: 5\n")),
        ("shell", with("    depends: [implement]\n", "    depends: [implement]\n    shell: sh\n")), ("script", with("    depends: [tests]\n", "    depends: [tests]\n    script: rm\n")),
        ("preconditions", with("    depends: [human]\n", "    depends: [human]\n    preconditions: [x]\n")), ("run", with("    depends: [human]\n", "    depends: [human]\n    run: child\n")),
        ("a merge key", with("    depends: [human]\n", "    <<: {env: x}\n    depends: [human]\n")), ("with.extra", with("      prompt: \"Approve?\"\n", "      prompt: \"Approve?\"\n      sh: x\n")),
    ] { let m = refused(&src); assert!(m.contains("not accepted") || m.contains("only"), "{what}: {m}"); }
}
#[test]
fn a_command_that_is_not_exactly_the_cookers_is_refused_so_nothing_is_interpolated() {
    for src in [with("workflow check \"$COOKER_RUN\" tests", "workflow check \"$COOKER_RUN\" tests; rm -rf ~"), with("--role implement", "--role implement --x"), with("\"$COOKER_BIN\" workflow check", "sh -c x; \"$COOKER_BIN\" workflow check"),
        with("workflow step \"$COOKER_RUN\" review --role review", "workflow step $COOKER_RUN review --role review"), with("review --role review", "tests --role review"), with("workflow verify \"$COOKER_RUN\" verify", "workflow verify \"$COOKER_RUN\" other")] {
        assert!(refused(&src).contains("must be exactly") || refused(&src).contains("not one of the Cooker's") || refused(&src).contains("is not a"), "{src}");
    }
    assert!(refused(&with("    command: '\"$COOKER_BIN\" workflow check \"$COOKER_RUN\" tests'", "    command: echo hi")).contains("not one of the Cooker's"));
}
#[test]
fn the_graph_must_be_a_graph_with_one_human_step_that_rewinds_to_the_first_one() {
    assert!(refused(&with("depends: [implement]", "depends: [nothing]")).contains("not a step"));
    assert!(refused(&with("  - name: implement\n", "  - name: implement\n    depends: [verify]\n")).contains("circle"));
    assert!(refused(&with("    depends: [human]\n", "    depends: [human]\n  - name: verify\n    command: '\"$COOKER_BIN\" workflow verify \"$COOKER_RUN\" verify'\n")).contains("twice"));
    assert!(refused(&with("rewind_to: implement", "rewind_to: review")).contains("no dependency"));
    assert!(refused(&with("rewind_to: implement\n", "rewind_to: implement\n  - name: human2\n    id: human2\n    action: human.task\n    with: {push_back: {rewind_to: implement}}\n")).contains("exactly one human"));
    assert!(refused(&with("  - name: human\n    id: human\n", "  - name: human\n    id: other\n")).contains("`id` equal"));
    assert!(refused(&with("name: tdd\n", "name: Bad Name\n")).contains("a-z"));
}
#[test]
fn only_the_required_final_verify_step_can_follow_human_approval() {
    let (before_verify, _) = DAG.split_once("  - name: verify").unwrap();
    assert!(refused(before_verify).contains("needs a verify step"));
    assert!(refused(&with("depends: [human]", "depends: [review]")).contains("depending on the human step"));
    let later = r#"  - name: late
    command: '"$COOKER_BIN" workflow step "$COOKER_RUN" late --role implement'
    depends: [human]
"#;
    assert!(refused(&format!("{DAG}{later}")).contains("only the final verify step"));
}
#[test]
fn the_engine_reads_what_was_rendered_with_its_environment_exact_and_nothing_unsafe_in_it() {
    let d = Dag::parse(DAG).unwrap();
    let env = vec![("COOKER_BIN".to_string(), "/usr/bin/herdr-cooker".to_string()), ("COOKER_RUN".to_string(), "r1".to_string())];
    let out = d.render("abc123def456", &env).unwrap();
    assert!(out.starts_with("name: \"tdd-abc123def456\"\ntype: graph\nshell: bash\nenv:\n  - \"COOKER_BIN=/usr/bin/herdr-cooker\"\n"), "{out}");
    assert!(out.contains("command: \"\\\"$COOKER_BIN\\\" workflow step \\\"$COOKER_RUN\\\" implement --role implement\"") && out.contains("action: human.task") && out.contains("rewind_to: \"implement\""), "{out}");
    // a value a command line does not take safely is refused, not escaped
    for bad in ["/tmp/a b", "x;y", "$(x)", "a'b", ""] { assert!(d.render("h", &[("COOKER_BIN".into(), bad.into())]).is_err(), "{bad}"); }
    assert!(d.render("h", &[("bad key".into(), "x".into())]).is_err());
    // two readings of one workflow are one definition; a changed word is another
    assert_eq!(Dag::parse(DAG).unwrap().json(), d.json());
    assert_ne!(Dag::parse(&DAG.replace("Approve?", "Ship it?")).unwrap().json(), d.json());
}
