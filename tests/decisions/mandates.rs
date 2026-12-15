//! Writing, reading and revoking mandates: only the human's own turn writes them, a file that cannot be read delivers
//! nothing, and a revoked or changed one stops every decision made under it.
use super::*;

#[test]
fn a_mandate_is_written_listed_and_revoked_by_the_human_and_nothing_is_granted_by_default() {
    let w = pilot_world();
    assert!(ok(&["mandate", "list"]).contains("No mandates"));
    let said = mandate(&["--project", "proj", "--tasks", "proj/48-54", "--rights", "approve_plan,correct"]);
    assert!(said.contains("m1") && said.contains("proj tasks 48-54") && said.contains("revoke m1"), "{said}");
    let list = ok(&["mandate", "list"]);
    assert!(list.contains("m1 active") && list.contains("approve_plan,correct") && list.contains("no decisions yet"), "{list}");
    for bad in [vec!["--tasks", "proj", "--rights", "correct"], vec!["--tasks", "proj/9-3", "--rights", "correct"], vec!["--tasks", "proj/1-3", "--rights", "everything"], vec!["--tasks", "proj/1-3"]] {
        let mut a = vec!["mandate", "add", "--project", "proj"]; a.extend(bad);
        assert!(cli(&a).is_err(), "{a:?}");
    }
    assert!(ok(&["mandate", "revoke", "m1"]).contains("revoked"));
    assert!(refused(&["mandate", "revoke", "m1"]).contains("revoked already"));
    assert!(ok(&["mandate", "list"]).contains("m1 revoked"));
    let _ = w;
}

#[test]
fn a_mandates_file_that_cannot_be_read_is_an_error_and_never_no_mandate_and_the_ledger_is_kept() {
    let w = pilot_world();
    let co = all_rights(&w);
    working(&w);
    let id = w.add("Plan"); plan_ready(&id, "Plan");
    beat(&w);
    let before = decisions(&co);
    assert_eq!(before.len(), 1);
    let file = sw::store::files::data_dir().join("mandates.json");
    for bad in ["{ not json", "{\"version\":2,\"mandates\":[]}", "[]"] {
        std::fs::write(&file, bad).unwrap();
        assert!(refused_or_err(&["mandate", "list"]).contains("mandates"), "{bad}");
        end_turn(&w, &co);
        plan_ready(&id, "A new plan");
        beat(&w);
        assert_eq!(decisions(&co), before, "nothing was entered, settled or forgotten under {bad}");
    }
    assert_eq!(said(&w, &co).len(), 1);
}
fn refused_or_err(a: &[&str]) -> String { match cli(a) { Ok((_, s)) => panic!("{a:?}: {s}"), Err(e) => e.msg } }

#[test]
fn a_ledger_of_another_version_is_left_as_it_is_and_nothing_is_delivered() {
    let w = pilot_world();
    let co = all_rights(&w);
    working(&w);
    sw::coordinator::state::change(&co, |c| { c.put("decisions", json!({ "version": 9, "items": [] })); true }).unwrap();
    let id = w.add("Plan"); plan_ready(&id, "Plan");
    beat(&w);
    assert!(said(&w, &co).is_empty());
    assert_eq!(sw::coordinator::state::get(&co).unwrap().at("decisions").i("version"), 9);
}

#[test]
fn a_mandate_of_another_coordinator_or_another_herdr_session_wakes_nobody_here() {
    let w = pilot_world();
    mandate(&["--machine", "--tasks", "proj/1-9", "--rights", "correct"]);
    working(&w);
    let id = w.add("Q"); asks(&id, "Which?");
    beat(&w);
    assert!(said(&w, &proj(&w)).is_empty());
    assert_eq!(said(&w, &Co::machine(&w.socket)).len(), 1, "the machine coordinator it names");
    // the same mandate as another session wrote it
    let file = sw::store::files::data_dir().join("mandates.json");
    let mut m: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    m["mandates"][0]["session"] = json!("another"); m["mandates"][0]["socket"] = json!("/other/herdr.sock");
    std::fs::write(&file, m.to_string()).unwrap();
    end_turn(&w, &Co::machine(&w.socket));
    asks(&id, "Which, then?");
    beat(&w);
    assert_eq!(said(&w, &Co::machine(&w.socket)).len(), 1);
}

#[test]
fn the_autopilot_and_the_human_notices_are_untouched_by_a_mandate() {
    let w = pilot_world();
    let co = all_rights(&w);
    working(&w);
    let id = w.add("Plan"); plan_ready(&id, "Plan");
    beat(&w);
    sw::notify::notify_pass(&sw::store::tasks::list(Default::default()));
    assert_eq!(task(&id).at("notice").s("event"), "needs you");
    assert!(!sw::autopilot::record::is_on(&co));
    assert!(ok(&["autopilot"]).contains("autopilot off"));
    // a coordinator on autopilot is still woken by its own wake, and a decision in its queue is no message of the human's
    ok(&["autopilot", "on", "--project", "proj", "--goal", "Docs"]);
    assert!(sw::autopilot::record::is_on(&co));
}

#[test]
fn revoking_takes_back_what_waits_in_the_queue_and_what_is_pending_and_no_new_decision_is_made() {
    let w = pilot_world();
    let co = all_rights(&w);
    working(&w);
    let (a, b) = (w.add("A"), w.add("B"));
    plan_ready(&a, "Plan A");
    sw::coordinator::decide::pass(&sw::store::tasks::list(Default::default()), &w.socket);
    assert_eq!(state_of(&co, &a), "queued");
    plan_ready(&b, "Plan B"); // a second one, pending behind the one in the queue
    ok(&["mandate", "revoke", "m1"]);
    sw::coordinator::decide::pass(&sw::store::tasks::list(Default::default()), &w.socket);
    assert_eq!(state_of(&co, &a), "stale");
    assert!(sw::coordinator::state::get(&co).unwrap().arr("queue").is_empty(), "nothing of it is left to be typed");
    drain();
    assert!(said(&w, &co).is_empty());
    assert!(decisions(&co).iter().all(|i| i.s("task") != b), "{:?}", decisions(&co));
    // a new mandate is a new authorization: the plan that was stale stays so, and what waits now is decided under it
    mandate(&["--project", "proj", "--tasks", "proj/2", "--rights", "approve_plan"]);
    beat(&w);
    assert_eq!(said(&w, &co).len(), 1);
    assert_eq!(decisions(&co).iter().filter(|i| i.s("task") == b).count(), 1);
}

#[test]
fn a_coordinators_pane_that_herdr_gave_to_another_turn_inherits_no_decision() {
    let w = pilot_world();
    let (co, id) = {
        let co = all_rights(&w);
        working(&w);
        let id = w.add("Plan"); plan_ready(&id, "Plan");
        beat(&w);
        in_turn(&w, &co);
        (co, id)
    };
    // the turn ends and the human types in the coordinator's own terminal: the same pane, no longer the decision's turn
    end_turn(&w, &co);
    assert!(sw::coordinator::decide_turn::decision_turn(&co).is_none());
    // a pane id of a task that was given away: nothing is fenced and nothing is allowed by it
    let a = sw::cli::flags::parse(&["approve".into(), id.clone()]);
    assert!(sw::coordinator::decide_fence::begin("approve", &a.pos, &a.flags).unwrap().is_none());
}
