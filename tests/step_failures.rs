//! A step that fails before its result: a refused model, a passing provider error, an agent that stops. None of it ends
//! in `running` for ever, none starts another agent, session, model or attempt by itself (that is a policy's to decide,
//! with a person), and a person's answer resumes the same attempt. An ordinary task goes its own way beside a step.
use crate::common;
use common::step::*;
use common::*;
use serde_json::json;
use sw::exec::begin::steps_of;
use sw::exec::finish::barrier;
use sw::exec::status::Status;
use sw::json::*;
use sw::store::handovers::handovers;

fn chatgpt_list() {
    let v = json!({ "codex": { "at": sw::clock::now(), "taken": ["gpt-6.1-sol", "gpt-6-luna", "codex-auto-review"], "shown": ["gpt-6.1-sol", "gpt-6-luna"], "signin": "ChatGPT sign-in (pro plan)", "from": "codex app-server" } });
    std::fs::write(sw::store::files::data_dir().join("models.json"), v.to_string()).unwrap();
}
/// Everything about "another agent, model, session or attempt" that did not happen.
fn nothing_else(w: &World, id: &str, r: &sw::exec::ids::Ref, why: &str) {
    let t = task(id);
    assert_eq!(starts(w).len(), 1, "{why}: one agent start: {:?}", calls(w));
    assert_eq!(prompts(w, t.at("link").s("pane")).len(), 1, "{why}");
    assert!(handovers(&t).is_empty(), "{why}: no hand-over");
    assert_eq!((steps_of("r1").unwrap().len(), now(r).attempt), (1, 1), "{why}: no second attempt");
    assert_eq!(sw::store::tasks::list(Default::default()).iter().filter(|t| sw::step::mark::is(t)).count(), 1, "{why}: no second row");
}

#[test]
fn a_refused_model_gives_a_step_no_other_model_session_or_attempt_and_waits_for_a_person() {
    let w = cut_world("30", json!({ "worker.agent": "codex/gpt-6.1" }));
    chatgpt_list();
    let u = unit(&w, "u1");
    let s = planned(&u, "plan", &[]);
    w.script(json!({ "worker": [{ "ends": "codex-model-not-supported" }] }));
    let id = start(&w, &s.at());
    let t = settle(&id);
    assert_eq!(t.s("stage"), "failed", "{}", t.s("msg"));
    let now = now(&s.at());
    assert_eq!((now.status, now.outcome, now.session.as_deref()), (Status::NeedsHuman, None, Some(id.as_str())));
    assert!(barrier(&now).is_err());
    assert!(!starts(&w)[0].is_empty() && calls(&w).iter().filter(|c| c.starts_with("agent start") && c.contains(" -m ")).count() == 1, "{:?}", calls(&w));
    nothing_else(&w, &id, &s.at(), "refused model");
}

#[test]
fn a_passing_provider_error_is_held_for_a_person_and_the_answer_resumes_the_same_attempt() {
    let w = cut_world("120000,240000", json!({ "worker.agent": "pi" }));
    let u = unit(&w, "u1");
    let s = planned(&u, "plan", &["plan.md"]);
    w.script(json!({ "worker": [{ "ends": "pi-socket-closed" }, answers(&s, "approved", &[("plan.md", "ok")])] }));
    let id = start(&w, &s.at());
    let t = settle(&id);
    // An ordinary task would be told to carry on by itself after a wait: a step waits for a person, now.
    assert_eq!(t.s("stage"), "failed");
    assert!(t.at("waiting").is_null(), "{:?}", t.at("waiting"));
    assert_eq!(now(&s.at()).status, Status::NeedsHuman);
    nothing_else(&w, &id, &s.at(), "passing error");
    // The person says to go on: the same attempt runs again and ends with a result of its own.
    sw::actions::talk::tell(&id, "Carry on.", false).unwrap();
    let t = settle(&id);
    let done = now(&s.at());
    assert_eq!((done.status, done.attempt, t.s("stage"), done.session.as_deref()), (Status::Completed, 1, "done", Some(id.as_str())), "{}", t.at("failure"));
    assert!(barrier(&done).is_ok());
    assert_eq!(steps_of("r1").unwrap().len(), 1);
}

#[test]
fn an_ordinary_task_goes_its_own_way_beside_a_step() {
    let w = world();
    let u = unit(&w, "u1");
    let s = planned(&u, "plan", &[]);
    w.script(json!({ "worker": [answers(&s, "approved", &[]), step(1)], "reviewer": [json!({ "verdict": { "meets": true, "findings": [], "text": "Looks right." } })] }));
    let sid = start(&w, &s.at());
    settle(&sid);
    let id = w.add("Ordinary");
    delegate(&id);
    let t = settle(&id);
    assert_eq!(t.s("stage"), "approval", "{}", t.at("failure"));
    assert!(!sw::step::mark::is(&t));
    // Its rules are the task's: its own branch is committed and delivered by the board; a step's say none of that.
    let rules = |id: &str| { let a = agent_of(&w, task(id).at("link").s("pane")); let args: Vec<String> = a.arr("args").iter().map(text).collect(); read(std::path::Path::new(&args[args.iter().position(|x| x == "--append-system-prompt-file").unwrap() + 1])) };
    let (mine, theirs) = (rules(&id), rules(&sid));
    assert!(mine.contains("opens the pull request") && mine.contains("Your work only counts as done") || mine.contains("Commit your work on this branch"), "{mine}");
    assert!(theirs.contains("do not commit, push, open a pull request") && theirs.contains("result.json") && !theirs.contains("opens the pull request"), "{theirs}");
}

fn marked_done(id: &str) -> Obj { sw::actions::filing::report(id, sw::actions::filing::Report { state: "done".into(), ..Default::default() }).unwrap(); task(id) }

#[test]
fn a_person_marking_the_row_done_ends_the_step_only_with_its_result_and_never_leaves_it_running() {
    // No result: saying done is no result. The row is not done, the step waits for a person, its unit stays held.
    let w = world();
    let u = unit(&w, "u1");
    let s = planned(&u, "plan", &[]);
    w.script(json!({ "worker": [{ "status": "working" }] }));
    let id = start(&w, &s.at());
    settle(&id);
    assert_eq!(now(&s.at()).status, Status::Running);
    let t = marked_done(&id);
    assert_eq!((t.s("stage"), now(&s.at()).status), ("asks", Status::NeedsHuman), "{}", t.s("msg"));
    assert!(t.s("msg").contains("Marked done, but No valid result"), "{}", t.s("msg"));
    assert!(barrier(&now(&s.at())).is_err());
}

#[test]
fn a_person_marking_the_row_done_with_the_result_written_completes_the_step() {
    let w = world();
    let u = unit(&w, "u1");
    let s = planned(&u, "plan", &["plan.md"]);
    let mut turn = answers(&s, "approved", &[("plan.md", "ok")]);
    turn["status"] = json!("working"); turn.as_object_mut().unwrap().remove("note");
    w.script(json!({ "worker": [turn] }));
    let id = start(&w, &s.at());
    settle(&id);
    let t = marked_done(&id);
    let done = now(&s.at());
    assert_eq!((t.s("stage"), done.status, done.outcome), ("done", Status::Completed, Some(sw::exec::status::Outcome::Approved)), "{}", t.s("msg"));
    assert!(barrier(&done).is_ok());
}

#[test]
fn what_a_step_writes_in_its_unit_is_not_left_untracked() {
    let w = world();
    let u = unit(&w, "u1");
    let s = planned(&u, "plan", &["plan.md"]);
    w.script(json!({ "worker": [answers(&s, "approved", &[("plan.md", "ok")])] }));
    settle(&start(&w, &s.at()));
    assert_eq!(now(&s.at()).status, Status::Completed);
    assert_eq!(git(std::path::Path::new(&u.worktree), &["status", "--porcelain"]), "");
}
