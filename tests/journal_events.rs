//! The journal's events of what a person follows on a task, read off the change to its record (journal/observe.rs):
//! who started a turn (the board, or you typing in the agent's own box, also in a task already working, once), a turn
//! you typed, commits, a hand-over, a plan approved, a question, an error, the live summary's tokens apart; and the
//! count a live summary is made again for (`liveRev`), which only those events move.
use crate::common;
use common::*;
use serde_json::{json, Value};
use sw::journal::{self, metrics};
use sw::json::*;
use sw::store::tasks::patch;

fn events(id: &str, kind: &str) -> Vec<Value> { journal::read().0.into_iter().filter(|e| e.s("taskId") == id && e.s("eventType") == kind).collect() }
fn rev(id: &str) -> i64 { task(id).at("liveRev").i("n") }

#[test]
fn a_turn_is_started_by_the_board_or_typed_in_its_own_box_and_said_once() {
    let w = world();
    let id = w.add("One");
    patch(&id, |t| { t.put("stage", "working"); t.put("turnOpen", true); t.put("turnBy", "start"); }).unwrap();
    // Typed in the agent's box while the task already works (its turn handled, the stage unchanged): once.
    patch(&id, |t| { t.put("turnOpen", false); }).unwrap();
    patch(&id, |t| { t.put("turnOpen", true); t.put("turnBy", "typed"); }).unwrap();
    patch(&id, |t| { t.put("msg", "a flap: still that turn"); }).unwrap();
    // From a stage that waited for you, typed in its box.
    patch(&id, |t| { t.put("stage", "approval"); t.put("turnOpen", false); }).unwrap();
    patch(&id, |t| { t.put("stage", "working"); t.put("turnOpen", true); t.put("turnBy", "typed"); }).unwrap();
    assert_eq!(events(&id, "agent.started").iter().map(|e| e.t("by")).collect::<Vec<_>>(), ["board", "outside", "outside"]);
}

#[test]
fn what_a_person_follows_is_an_event_without_words_and_only_it_moves_the_live_summary() {
    let w = world();
    let id = w.add("One");
    patch(&id, |t| t.put("stage", "working")).unwrap();
    let r0 = rev(&id);
    // Tokens, flaps and the live summary's own writes: no new summary is due.
    patch(&id, |t| { t.put("spent", json!({ "byRole": { "worker": { "input": 5, "requests": 1 } } })); t.put("msg", "x"); }).unwrap();
    patch(&id, |t| { t.put("liveSummary", json!({ "at": 1, "rev": 9, "body": { "summary": "s" } })); t.put("liveAttempt", json!({ "at": 1 })); t.put("liveUsage", json!({ "input_tokens": 40, "output_tokens": 8, "calls": 1 })); }).unwrap();
    assert_eq!(rev(&id), r0);
    // A turn you typed, a turn handled with its commits, a check's end, a review: each moves it once.
    patch(&id, |t| t.put("typedIn", json!({ "n": 1, "batch": [{ "by": "you", "at": 77 }], "turn": "m1" }))).unwrap();
    patch(&id, |t| t.put("handled", json!({ "at": sw::clock::now(), "msg": "m1", "commits": 2 }))).unwrap();
    patch(&id, |t| t.put("stage", "checking")).unwrap();
    patch(&id, |t| t.put("stage", "working")).unwrap();
    patch(&id, |t| t.put("reviews", json!([{ "round": 1, "meets": true }]))).unwrap();
    assert_eq!(rev(&id), r0 + 4);
    assert_eq!(events(&id, "human.intervened").iter().map(|e| (e.t("by"), e.i("at"))).collect::<Vec<_>>(), [("you".to_string(), 77)]);
    assert_eq!(events(&id, "agent.committed")[0].i("commits"), 2);
    // A hand-over, a plan approved, a question, errors of the agent and of the board.
    patch(&id, |t| t.put("handovers", json!([{ "role": "worker", "from": "claude", "to": "codex", "why": "out of allowance" }]))).unwrap();
    patch(&id, |t| t.put("plan", json!({ "approvedAt": 5, "approvedBy": "reviewer" }))).unwrap();
    patch(&id, |t| t.put("blocked", json!({ "at": 6, "kind": "question", "msg": "Which file?" }))).unwrap();
    patch(&id, |t| t.put("failure", json!({ "at": 7, "stage": "agent", "detail": "secret words" }))).unwrap();
    patch(&id, |t| t.put("failure", json!({ "at": 8, "stage": "check", "detail": "more words" }))).unwrap();
    assert_eq!(events(&id, "agent.fallback").iter().map(|e| (e.t("from"), e.t("to"))).collect::<Vec<_>>(), [("claude".to_string(), "codex".to_string())]);
    assert_eq!(events(&id, "plan.approved")[0].s("role"), "reviewer");
    assert_eq!(events(&id, "decision.requested")[0].s("kind"), "question");
    assert_eq!((events(&id, "agent.error").len(), events(&id, "task.error").iter().map(|e| e.t("stage")).collect::<Vec<_>>()), (1, vec!["check".to_string()]));
    let all = journal::read().0.iter().map(|e| e.to_string()).collect::<String>();
    assert!(!all.contains("secret words") && !all.contains("Which file?") && !all.contains("out of allowance"), "the journal holds no words");
    // The live summary's tokens are the summarizer's, apart from the delivery's.
    let m = metrics::report(0, "", &id);
    assert_eq!((m.at("roles").at("summarizer/live").i("input"), m.at("roles").at("summarizer").is_null()), (40, true), "{}", m.at("roles"));
}

#[test]
fn a_turns_commits_are_its_own_and_git_that_cannot_count_is_no_count() {
    let w = world_with(Opts { repo: true, settings: json!({ "review.when": "never" }), ..Default::default() });
    let id = to_approval(&w, "Work");
    let t = task(&id);
    assert_eq!((t.at("handled").i("commits"), t.at("handled").s("head").len()), (1, 40));
    assert_eq!(events(&id, "agent.committed").iter().map(|e| e.i("commits")).collect::<Vec<_>>(), [1]);
    // Where git cannot tell, it says so: no zero made up for it.
    let nowhere = std::env::temp_dir();
    assert!(sw::store::repos::rev_count(&nowhere, &["HEAD"]).is_err());
    assert!(!sw::finish::already::made_commits(&nowhere, "main", "HEAD", ""));
}
