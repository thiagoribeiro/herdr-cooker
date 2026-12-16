//! An agent the board could not start (a start, a workflow step or a first message that failed) wakes only the coordinator
//! whose mandate gives `correct`, once for each failure; it may be sent back, never approved; a login, a setup, a limit and
//! a task nobody delegated stay with the human.
use super::*;

fn key_of(co: &Co, id: &str) -> String { decisions(co).iter().find(|i| i.s("task") == id).map(|i| i.t("key")).unwrap() }
fn receipt(co: &Co, id: &str) -> String { sw::coordinator::decide_fence::read(&key_of(co, id)).unwrap().map(|r| r.t("state")).unwrap_or_default() }
/// The task has an agent's pane: `retry` reaches an agent task only (a start refused before one existed is no decision).
fn with_pane(id: &str) { set(id, |t| t.put("link", json!({ "pane": "w:p9" }))); }
/// The task's start failed as the board writes it (delegate/jobs.rs), `at` telling one failure from the next.
fn failed(id: &str, stage: &str, auth: bool, at: i64) {
    set(id, |t| {
        t.put("stage", "failed"); t.put("msg", "Could not start the agent"); t.put("reviewedHead", Value::Null);
        t.put("failure", json!({ "stage": stage, "title": "Could not start the agent", "detail": "agent target pane w3C:p1 is not an available shell", "auth": auth, "agentCanFix": false, "at": at }));
    });
}

#[test]
fn a_start_that_failed_wakes_the_coordinator_once_may_only_be_retried_and_is_consumed_when_the_task_goes_on() {
    let w = pilot_world();
    let co = proj(&w);
    let id = to_approval(&w, "Work"); // a task with its agent's pane, so `retry` reaches it
    mandate(&["--project", "proj", "--tasks", "proj/1-9", "--rights", "correct"]);
    working(&w);
    failed(&id, "start", false, 1);
    for _ in 0..3 { beat(&w); }
    let got = said(&w, &co);
    assert_eq!(got.len(), 1, "{:?}", prompts_of(&w, &co));
    assert!(got[0].contains(&id) && got[0].contains("\"kind\":\"blocked\"") && got[0].contains("correct") && !got[0].contains("approve"), "{}", got[0]);
    assert_eq!(decisions(&co).len(), 1);
    assert!(!sw::autopilot::record::is_on(&co), "autopilot stays off");
    assert!(sw::coordinator::state::get(Co::top(&w.socket)).is_none() && sw::coordinator::state::get(Co::machine(&w.socket)).is_none());
    // in its turn: never a yes, `retry` is the one action, and a second one is refused
    in_turn(&w, &co);
    assert!(refused(&["approve", &id]).contains("never allows approve"));
    assert!(refused(&["approve", &id, "--anyway"]).contains("Refused"));
    assert_eq!(receipt(&co, &id), "");
    ok(&["retry", &id]);
    assert_ne!(receipt(&co, &id), "", "the one action went through the fence");
    assert!(refused(&["retry", &id]).contains("already acted on"));
    // the task goes on: the decision is consumed
    in_pane(&w, "");
    set(&id, |t| { t.put("stage", "working"); t.put("failure", Value::Null); });
    beat(&w);
    assert_eq!(state_of(&co, &id), "consumed", "{:?}", decisions(&co));
    // it fails to start again: another failure, another decision, and one more message
    end_turn(&w, &co);
    failed(&id, "start", false, 2);
    beat(&w); beat(&w);
    assert_eq!(decisions(&co).len(), 2, "{:?}", decisions(&co));
    assert_eq!(said(&w, &co).len(), 2, "{:?}", prompts_of(&w, &co));
}

#[test]
fn a_workflow_step_or_first_message_that_failed_is_a_decision_too() {
    let w = pilot_world();
    let co = proj(&w);
    mandate(&["--project", "proj", "--tasks", "proj/1-9", "--rights", "correct"]);
    working(&w);
    let (a, b) = (w.add("A"), w.add("B"));
    with_pane(&a); with_pane(&b);
    failed(&a, "workflow", false, 1);
    failed(&b, "send", false, 1);
    beat(&w);
    assert_eq!(said(&w, &co).len(), 1, "both in one message");
    assert_eq!(decisions(&co).len(), 2);
}

#[test]
fn a_start_refused_before_any_agent_pane_existed_is_no_decision_because_retry_could_not_act_on_it() {
    let w = pilot_world();
    let co = proj(&w);
    mandate(&["--project", "proj", "--tasks", "proj/1-9", "--rights", "correct"]);
    working(&w);
    let id = w.add("No pane");
    failed(&id, "start", false, 1);
    beat(&w);
    assert!(decisions(&co).is_empty() && said(&w, &co).is_empty(), "{:?}", decisions(&co));
}

#[test]
fn a_login_a_setup_the_agents_own_failure_a_missing_right_and_a_task_nobody_delegated_stay_with_the_human() {
    let w = pilot_world();
    let co = proj(&w);
    mandate(&["--project", "proj", "--tasks", "proj/1-4", "--rights", "approve_plan"]);
    working(&w);
    let ids: Vec<String> = (1..=4).map(|i| w.add(&format!("T{i}"))).collect();
    for id in &ids { with_pane(id); }
    failed(&ids[0], "start", false, 1); // in range, but `correct` is not given
    mandate(&["--project", "proj", "--tasks", "proj/2-4", "--rights", "correct"]);
    failed(&ids[1], "start", true, 1); // a login
    failed(&ids[2], "setup", false, 1);
    failed(&ids[3], "agent", false, 1);
    let out = w.add("Out of range");
    with_pane(&out);
    mandate(&["--project", "proj", "--tasks", "proj/1-4", "--rights", "correct"]);
    failed(&out, "start", false, 1);
    beat(&w);
    let tasks: Vec<String> = decisions(&co).iter().map(|i| i.t("task")).collect();
    assert_eq!(tasks, vec![ids[0].clone()], "only the task the mandate gives `correct` for: {:?}", decisions(&co));
    assert!(said(&w, &co).iter().all(|p| !p.contains(&ids[1]) && !p.contains(&ids[2]) && !p.contains(&ids[3]) && !p.contains(&out)));
}
