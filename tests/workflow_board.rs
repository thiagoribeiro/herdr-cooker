//! The workflows screen of the board (alt+e): the runs a command line started are there when the board is opened again, each state is
//! said in words (never a success for a doubt), every action asks first about the object it was shown and the library refuses a stale
//! one where it applies the effect, a run starts from an empty list with the workflow and policy shown, and a step's session and logs
//! are the ones of the selected attempt, or say why there are none.
use crate::common;
use common::board::open;
use common::workflow::*;
use serde_json::json;
use sw::json::*;
use sw::workflow::{decide, rounds};

fn at_human(f: &Wf) { f.eng.says("r1", "running", &[]); f.to_human("approved"); f.eng.says("r1", "waiting", &[("human", "waiting")]); }
fn screen(f: &Wf) -> common::board::Board { let mut b = open(&f.w.root, 40); b.press(&["alt+e"]); b }
fn exists(run: &str, file: &str) -> bool { sw::workflow::dir(run).unwrap().join(file).exists() }

#[test]
fn a_run_started_by_the_command_line_is_the_same_run_when_the_board_is_closed_and_opened_again() {
    let f = started(json!({}));
    at_human(&f);
    let mut b = screen(&f);
    let t = b.text();
    assert!(t.contains("r1") && t.contains("waiting human") && t.contains("tdd"), "{t}");
    let first = sw::workflow::runs::view("r1", &*f.eng);
    drop(b);
    let mut again = screen(&f);
    assert!(again.text().contains("r1"));
    assert_eq!(sw::workflow::runs::view("r1", &*f.eng), first, "the same projection of the same records");
    assert_eq!(sw::workflow::runs::runs(), vec!["r1".to_string()]);
}
#[test]
fn a_doubt_is_never_drawn_as_a_success_and_a_run_that_cannot_be_read_is_unknown_with_its_reason() {
    let f = started(json!({}));
    f.eng.down.set(true);
    let mut b = screen(&f);
    let t = b.text();
    assert!(t.contains("unknown") && !t.contains("succeeded"), "{t}");
    f.eng.down.set(false);
    f.eng.says("r1", "succeeded", &[]);
    let v = sw::workflow::runs::view("r1", &*f.eng);
    assert_eq!(v.s("state"), "unknown", "the engine's success is not enough: steps are not approved");
    std::fs::remove_file(sw::workflow::dir("r1").unwrap().join("start.json")).unwrap();
    assert_eq!(sw::workflow::runs::view("r1", &*f.eng).s("state"), "unknown");
}
#[test]
fn steps_say_what_blocks_them_and_each_attempt_its_model_tokens_artifacts_and_that_the_cost_is_not_known() {
    let f = started(json!({}));
    f.eng.says("r1", "running", &[("implement", "running")]);
    let v = sw::workflow::runs::view("r1", &*f.eng);
    let tests = v.arr("steps").iter().find(|s| s.s("step") == "tests").unwrap();
    assert!(tests.s("blocked").contains("waits for implement"), "{tests}");
    f.eng.says("r1", "running", &[]);
    f.agent("implement", "implement", "approved", &[("impl.md", "done\n")]);
    let v = sw::workflow::runs::view("r1", &*f.eng);
    let a = v.arr("attempts").iter().find(|a| a.s("step") == "implement").unwrap();
    assert_eq!((a.s("model"), a.at("outputs").as_array().map(|o| o.len())), ("claude/opus", Some(1)), "{a}");
    let mut b = screen(&f);
    b.press(&["down", "down"]);
    let t = b.text();
    assert!(t.contains("model claude/opus") && t.contains("cost unknown") && t.contains("artifacts: impl.md"), "{t}");
}
#[test]
fn an_approval_is_about_the_object_asked_and_a_tree_changed_after_the_question_refuses_it_and_writes_nothing() {
    let f = started(json!({}));
    at_human(&f);
    let mut b = screen(&f);
    b.press(&["down", "ctrl+l"]);
    assert!(b.s.ask.is_some(), "{}", b.text());
    assert!(b.text().contains("Approve r1"), "{}", b.text());
    common::step::put(&f.unit(), "late.txt", "changed after the question\n"); // a person in the session
    b.press(&["y"]);
    assert!(b.s.msg.contains("not open") || b.s.msg.contains("changed"), "{}", b.s.msg);
    assert!(!exists("r1", "approval-0.json") && f.eng.count("complete") == 0);
    // what is there now says it: the evidence is not open, and approving is refused again with its reason
    b.press(&["esc"]); b.load();
    assert!(b.text().contains("Evidence changed"), "{}", b.text());
}
#[test]
fn what_a_question_is_about_is_the_run_it_was_asked_for_even_when_another_run_is_listed_first_by_the_time_it_is_answered() {
    let f = started(json!({}));
    at_human(&f);
    let mut b = screen(&f);
    b.press(&["down", "ctrl+l"]);
    assert!(b.s.ask.is_some() && b.text().contains("Approve r1, round 0?"), "{}", b.text());
    // meanwhile a newer run takes the first place of the list
    let i = intent(&f.w);
    sw::clock::set(Some(sw::clock::now() + 5000));
    sw::workflow::start::start(&*f.eng, &asked(&f.w, "r2", &f.policy, &i)).unwrap();
    b.load();
    assert_eq!(sw::workflow::runs::runs(), vec!["r2".to_string(), "r1".to_string()]);
    b.press(&["y"]);
    assert!(exists("r1", "approval-0.json") && !exists("r2", "approval-0.json"));
    assert_eq!((f.eng.count("complete:human"), b.s.flows.as_ref().unwrap().run.as_str()), (1, "r1"));
}
#[test]
fn a_round_that_went_on_after_the_question_refuses_the_fix_and_touches_nothing_of_the_new_round() {
    let f = started(json!({}));
    f.eng.says("r1", "running", &[]);
    f.to_human("changes_required");
    f.eng.says("r1", "failed", &[("review", "failed")]);
    let mut b = screen(&f);
    b.press(&["down", "ctrl+r"]);
    assert!(b.text().contains("Send r1 back for another round?"), "{}", b.text());
    decide::fix(&*f.eng, "r1", None).unwrap(); // somebody else did it from the command line
    // asked again for the same round it only finds that round (nothing new)...
    assert_eq!((rounds::current("r1", "implement").unwrap(), f.eng.count("retry:implement")), (1, 1));
    // ...but once round 1 went on, the old question is about another object
    f.agent("implement", "implement", "approved", &[("impl.md", "done\n")]);
    f.eng.says("r1", "failed", &[("review", "failed")]);
    b.press(&["y"]);
    assert!(b.s.msg.contains("changed after you were asked") && b.s.msg.contains("round 1 now, not 0"), "{}", b.s.msg);
    assert_eq!((rounds::current("r1", "implement").unwrap(), f.eng.count("retry:implement")), (1, 1), "no second round, no second retry");
}
#[test]
fn a_failed_step_is_tried_again_from_the_screen_and_a_new_attempt_made_meanwhile_refuses_the_old_question() {
    let f = started(json!({ "max_retries": 2 }));
    f.eng.says("r1", "running", &[]);
    let s = f.made("implement", "implement");
    sw::exec::seal::baseline(&s.at(), || sw::exec::seal::take(std::path::Path::new(&s.spec.unit.worktree), &[], "r1")).unwrap();
    sw::exec::launch::claim_launch(&s.at()).unwrap();
    sw::exec::finish::finish(&s.at(), sw::exec::finish::End { status: sw::exec::status::Status::Failed, outcome: None, proof: Some(sw::exec::status::Proof::new(sw::exec::status::ProofKind::NeverStarted, "test")), usage: None }).unwrap();
    f.eng.says("r1", "failed", &[("implement", "failed")]);
    let mut b = screen(&f);
    b.press(&["down", "down", "ctrl+l"]);
    assert!(b.text().contains("Try implement of r1 again?"), "{}", b.text());
    sw::workflow::control::retry(&*f.eng, "r1", "implement", None).unwrap(); // attempt 2, from the command line
    f.eng.says("r1", "failed", &[("implement", "failed")]);
    b.press(&["y"]);
    assert!(b.s.msg.contains("attempt 2 now, not 1"), "{}", b.s.msg);
    assert_eq!(f.eng.count("retry:implement"), 1);
    assert_eq!(sw::exec::begin::steps_of("r1").unwrap().iter().filter(|s| s.step_id == "implement").count(), 2, "no attempt 3");
}
#[test]
fn cancel_asks_first_stops_the_run_through_the_commands_own_function_and_says_what_is_not_proved() {
    let f = started(json!({}));
    f.eng.says("r1", "running", &[]);
    let mut b = screen(&f);
    b.press(&["down", "ctrl+x"]);
    assert!(b.text().contains("Cancel r1?") && !sw::exec::cancel::run_cancelled("r1"));
    b.press(&["n"]);
    assert!(b.s.ask.is_none() && !sw::exec::cancel::run_cancelled("r1"), "no answers no");
    b.press(&["ctrl+x", "y"]);
    assert!(sw::exec::cancel::run_cancelled("r1") && f.eng.count("stop:r1") == 1);
    b.load();
    assert!(b.text().contains("cancelled"), "{}", b.text());
}
#[test]
fn words_typed_on_a_run_waiting_for_a_person_are_its_push_back_and_kept_if_the_answer_is_no() {
    let f = started(json!({}));
    at_human(&f);
    let mut b = screen(&f);
    b.press(&["down"]);
    b.typed("please add a test");
    b.press(&["enter"]);
    assert!(b.s.ask.is_some() && b.s.value().is_empty(), "{}", b.text());
    b.press(&["n"]);
    assert_eq!(b.s.value(), "please add a test", "the words are back in the box");
    b.press(&["enter", "y"]);
    assert_eq!(rounds::current("r1", "implement").unwrap(), 1);
    assert_eq!(String::from_utf8(std::fs::read(rounds::feedback("r1", 1).unwrap().unwrap().1).unwrap()).unwrap(), "please add a test");
    assert_eq!(f.eng.pushbacks.get(), 1);
}
#[test]
fn a_run_is_started_from_an_empty_list_with_the_workflow_and_policy_shown_and_what_was_shown_is_what_starts() {
    let w = common::world();
    catalog(DAG);
    let eng = FakeEngine::new();
    sw::workflow::dagu::set_fake(Some(eng.clone()));
    let one = policy(json!({}));
    let mut b = open(&w.root, 40);
    b.press(&["alt+e"]);
    let t = b.text();
    assert!(t.contains("No run yet") && t.contains("tdd (global)") && t.contains("policy "), "{t}");
    b.press(&["enter"]);
    assert!(b.s.msg.contains("Type what tdd should do"), "{}", b.s.msg);
    b.typed("Add a greeting.");
    b.press(&["enter"]);
    assert!(b.s.ask.as_ref().unwrap().q.contains("Start tdd as tdd-1?"), "{}", b.text());
    // the workflow changes after the question: what was shown is not what would start
    std::fs::write(sw::workflow::catalog::folder(sw::workflow::catalog::Origin::Global, std::path::Path::new("")).join("tdd/checks.json"), r#"{"tests":["sh","-c","exit 1"]}"#).unwrap();
    b.press(&["y"]);
    assert!(b.s.msg.contains("changed after you were asked"), "{}", b.s.msg);
    assert!(sw::workflow::snap::Start::load("tdd-1").unwrap().is_none() && eng.count("enqueue") == 0);
    assert_eq!(b.s.value(), "", "the words went with the question");
    b.press(&["esc"]);
    b.load();
    b.typed("Add a greeting."); b.press(&["enter", "y"]);
    let st = sw::workflow::snap::Start::must("tdd-1").unwrap();
    assert_eq!((st.policy_hash.as_str(), eng.count("enqueue:tdd-1")), (one.as_str(), 1));
    assert_eq!(std::fs::read(sw::workflow::snap::snap("tdd-1").unwrap().join("intent.md")).unwrap(), b"Add a greeting.");
    b.load();
    assert!(b.text().contains("tdd-1") && b.text().contains("queued"), "{}", b.text());
}
#[test]
fn a_policy_is_never_picked_for_the_person_when_several_fit_and_a_repo_workflow_that_is_not_trusted_is_not_started() {
    let w = common::world();
    catalog(DAG);
    let eng = FakeEngine::new();
    sw::workflow::dagu::set_fake(Some(eng.clone()));
    let (a, b2) = (policy(json!({ "max_rounds": 2 })), policy(json!({ "max_rounds": 3 })));
    assert_ne!(a, b2);
    let mut b = open(&w.root, 40);
    b.press(&["alt+e"]);
    assert!(b.text().contains("pick a policy (2 fit)"), "{}", b.text());
    b.typed("Add a greeting."); b.press(&["enter"]);
    assert!(b.s.ask.is_none() && b.s.msg.contains("Pick the policy"), "{}", b.s.msg);
    b.press(&["tab"]);
    assert!(b.text().contains("policy "), "{}", b.text());
    // a workflow of the repo, with nobody having trusted its bytes
    catalog_in(&w.root.join(".herdr-cooker/workflows"), "rw", &DAG.replacen("name: tdd", "name: rw", 1));
    b.press(&["esc"]); b.load(); // the words are put away
    b.press(&["right"]);
    b.typed("Add a greeting.");
    assert!(b.text().contains("rw (repo)"), "{}", b.text());
    b.press(&["enter"]);
    assert!(b.s.ask.is_none() && b.s.msg.contains("not trusted"), "{}", b.s.msg);
    assert_eq!(eng.count("enqueue"), 0);
}
#[test]
fn the_session_of_the_selected_attempt_opens_and_a_step_without_one_says_why() {
    let f = started(json!({}));
    f.eng.says("r1", "running", &[]);
    f.agent("implement", "implement", "approved", &[("impl.md", "done\n")]);
    let mut b = screen(&f);
    b.press(&["down", "down"]); // the first step: implement
    b.load();
    let a = sw::board::update::flows::attempt(&b.s).cloned().unwrap();
    assert!(a.has("session") && sw::board::update::flows::session(&b.s, &a).is_ok(), "{a}");
    let fx = b.hold("alt+o");
    assert!(matches!(fx.as_slice(), [sw::board::update::Effect::Run(sw::board::job::Job::OpenAgent { id, .. })] if *id == a.t("session")), "{fx:?}");
    assert!(b.text().contains("logs:"), "{}", b.text());
    // a step that never launched: no session, said
    b.press(&["down", "down", "down", "down"]); // verify
    b.press(&["alt+o"]);
    assert!(b.s.msg.contains("no session yet") || b.s.msg.contains("Pick a run"), "{}", b.s.msg);
    let gone = json!({ "session": "nowhere/9" });
    assert!(sw::board::update::flows::session(&b.s, &gone).unwrap_err().contains("not on this board's list"));
}
const PAGE: &str = include_str!("../crates/web/src/webui/page/flows.js");
const BOARD_JS: &str = include_str!("../crates/web/src/webui/page/board.js");

#[test]
fn the_web_board_shows_the_same_run_with_the_terminals_words_asks_before_acting_and_refuses_a_watcher() {
    let f = started(json!({}));
    at_human(&f);
    let snap = common::board::web(&f.w, "press", json!({ "id": "workflows" }));
    let words = |v: &serde_json::Value| v.arr("rows").iter().map(|r| r.arr("line").iter().map(|p| p.s("t")).collect::<String>()).collect::<Vec<_>>().join("\n");
    let rows = words(&snap.at("flows"));
    assert!(rows.contains("＋ start") && rows.contains("r1") && rows.contains("waiting human"), "{rows}");
    let snap = common::board::web(&f.w, "flowpick", json!({ "run": "r1", "step": "" }));
    assert!(snap.at("flows").arr("rows").iter().any(|r| r.b("on") && r.s("run") == "r1"));
    assert!(snap.arr("actions").iter().any(|a| a.s("id") == "yes"), "{}", snap.at("actions"));
    // a button asks first; nothing is done until the answer
    let asked = common::board::web(&f.w, "press", json!({ "id": "yes" }));
    assert!(asked.at("ask").t("q").contains("Approve r1") && !exists("r1", "approval-0.json"));
    // a device that only watches can look and cannot answer
    assert!(common::board::web_as(&f.w, "test", "send", json!({ "text": "yes", "role": "watch" })).unwrap_err().contains("can only watch"));
    assert!(common::board::web_as(&f.w, "test", "press", json!({ "id": "sayYes", "role": "watch" })).unwrap_err().contains("can only watch"));
    assert!(!exists("r1", "approval-0.json"));
    common::board::web(&f.w, "press", json!({ "id": "sayYes" }));
    assert!(exists("r1", "approval-0.json"));
}
#[test]
fn the_web_board_starts_a_run_from_an_empty_list_the_way_the_terminal_does() {
    let w = common::world();
    catalog(DAG);
    let eng = FakeEngine::new();
    sw::workflow::dagu::set_fake(Some(eng.clone()));
    policy(json!({}));
    let snap = common::board::web(&w, "press", json!({ "id": "workflows" }));
    let st = snap.at("flows").at("start");
    assert_eq!((st.arr("workflows").len(), st.arr("policies").len()), (1, 1), "{st}");
    assert!(!snap.at("flows").at("empty").is_null());
    let kept = common::board::web(&w, "send", json!({ "text": "Add a greeting." }));
    assert!(kept.at("ask").t("q").contains("Start tdd as tdd-1?"), "{}", kept.at("ask"));
    assert_eq!(eng.count("enqueue"), 0);
    let done = common::board::web(&w, "press", json!({ "id": "sayYes" }));
    assert_eq!(eng.count("enqueue:tdd-1"), 1);
    assert!(done.at("flows").arr("rows").iter().any(|r| r.s("run") == "tdd-1"), "{}", done.at("flows"));
}
#[test]
fn the_page_draws_what_the_board_sends_and_every_button_is_the_boards_own_key() {
    for part in ["f.rows.map", "ink(r.line)", "f.detail.flatMap", "snap.actions", "onPress(b.id)", "onTap(r.run, r.step)", "onSend(text)", "f.start"] { assert!(PAGE.contains(part), "{part}"); }
    assert!(BOARD_JS.contains(r#"call("flowpick""#) && BOARD_JS.contains(r#"press("back")"#) && BOARD_JS.contains(r#"classList.toggle("has-flows""#));
}
