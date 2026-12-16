//! A plan or a delivery that waits wakes only the mandated coordinator, with autopilot off, once for each object.
use super::*;

#[test]
fn a_plan_and_a_delivery_that_wait_wake_only_the_coordinator_the_human_named_with_autopilot_off() {
    let w = pilot_world();
    let co = all_rights(&w);
    working(&w);
    let (a, b) = (w.add("Plan one"), w.add("Delivery two"));
    plan_ready(&a, "The plan.");
    beat(&w);
    let got = said(&w, &co);
    assert_eq!(got.len(), 1, "{:?}", prompts_of(&w, &co));
    assert!(got[0].contains(&a) && got[0].contains("\"kind\":\"plan\"") && got[0].contains("approve_plan"), "{}", got[0]);
    assert!(!sw::autopilot::record::is_on(&co), "autopilot stays off");
    assert!(sw::coordinator::state::get(Co::top(&w.socket)).is_none() && sw::coordinator::state::get(Co::machine(&w.socket)).is_none(), "no other coordinator was woken");
    assert_eq!(state_of(&co, &a), "delivered");
    // in its turn: the second waits, and is told when it is at rest
    delivery_ready(&b, "abc123");
    beat(&w);
    assert_eq!(said(&w, &co).len(), 1);
    assert_eq!(state_of(&co, &b), "pending");
    assert!(decisions(&co).iter().any(|i| i.s("task") == b && i.s("why").contains("in a turn")), "{:?}", decisions(&co));
    end_turn(&w, &co);
    beat(&w);
    let got = said(&w, &co);
    assert_eq!(got.len(), 2, "{:?}", prompts_of(&w, &co));
    assert!(got[1].contains(&b) && got[1].contains("\"kind\":\"delivery\"") && got[1].contains("abc123"));
    // data, not the human's word: nothing it wrote is `last`, and no wake was counted
    assert_eq!(sw::coordinator::state::get(&co).unwrap().s("last"), "");
    assert_eq!(record(&co).i("woke"), 0);
}

#[test]
fn the_same_plan_or_commit_is_never_a_second_decision_and_a_new_one_is() {
    let w = pilot_world();
    let co = all_rights(&w);
    working(&w);
    let id = w.add("Plan");
    plan_ready(&id, "Plan v1");
    for _ in 0..3 { beat(&w); }
    assert_eq!(said(&w, &co).len(), 1);
    assert_eq!(decisions(&co).len(), 1);
    end_turn(&w, &co);
    for _ in 0..3 { beat(&w); }
    assert_eq!(said(&w, &co).len(), 1, "the one in its retry wait is not sent again at once");
    // sent back and written again: another plan, another decision
    plan_ready(&id, "Plan v2");
    beat(&w);
    let got = said(&w, &co);
    assert_eq!(got.len(), 2, "{got:?}");
    assert_eq!(decisions(&co).len(), 2);
    assert_eq!(decisions(&co)[0].s("state"), "stale", "{:?}", decisions(&co));
    // the same for a delivery: one commit, one decision; another commit, another
    let d = w.add("Delivery");
    delivery_ready(&d, "c1");
    end_turn(&w, &co); beat(&w); beat(&w);
    assert_eq!(decisions(&co).iter().filter(|i| i.s("task") == d).count(), 1);
    delivery_ready(&d, "c2");
    beat(&w);
    assert_eq!(decisions(&co).iter().filter(|i| i.s("task") == d).count(), 2);
}

#[test]
fn two_questions_of_one_stage_are_two_decisions_an_edited_one_replaces_it_and_the_same_one_is_one() {
    let w = pilot_world();
    let co = all_rights(&w);
    working(&w);
    let (a, b) = (w.add("A"), w.add("B"));
    asks(&a, "Which database?");
    asks(&b, "Which database?");
    beat(&w);
    let got = said(&w, &co);
    assert_eq!(got.len(), 1, "both in one message: {got:?}");
    assert!(got[0].contains(&a) && got[0].contains(&b) && got[0].contains("\"kind\":\"blocked\""));
    let keys: Vec<String> = decisions(&co).iter().map(|i| i.t("key")).collect();
    assert_eq!(keys.len(), 2);
    // the same question on the same stage and `since`: nothing new; another question on it: a new decision, the old one stale
    beat(&w);
    assert_eq!(decisions(&co).len(), 2);
    asks(&a, "Which database, really?");
    beat(&w);
    let list = decisions(&co);
    assert_eq!(list.len(), 3, "{list:?}");
    assert_eq!(list.iter().filter(|i| i.s("task") == a && i.s("state") == "stale").count(), 1);
    assert_eq!(state_of(&co, &b), "delivered", "the other one is not touched");
    // a permission prompt, a limit and a failed review stay with the human
    let c = w.add("C");
    set(&c, |t| { t.put("stage", "asks"); t.put("kind", "permission"); t.put("msg", "May I run rm?"); });
    beat(&w);
    assert!(decisions(&co).iter().all(|i| i.s("task") != c));
}

#[test]
fn a_task_nobody_delegated_stays_with_the_human_and_so_do_other_repos_ranges_and_rights() {
    let w = pilot_world();
    let co = proj(&w);
    working(&w);
    mandate(&["--project", "proj", "--tasks", "proj/2-3", "--rights", "approve_plan"]);
    let ids: Vec<String> = (1..=4).map(|i| w.add(&format!("T{i}"))).collect();
    for id in &ids { plan_ready(id, "A plan"); }
    delivery_ready(&ids[0], "h1"); // out of range: no mandate
    asks(&ids[2], "A question?"); // in range, but `correct` is not given
    beat(&w);
    let tasks: Vec<String> = decisions(&co).iter().map(|i| i.t("task")).collect();
    assert_eq!(tasks, vec![ids[1].clone()], "only the plan of task 2: {:?}", decisions(&co));
    assert!(sw::coordinator::state::get(Co::top(&w.socket)).is_none());
}

#[test]
fn without_a_mandate_the_board_is_as_it_was() {
    let w = pilot_world();
    working(&w);
    let id = w.add("Plain"); plan_ready(&id, "Plan");
    beat(&w);
    assert!(sw::coordinator::state::get(proj(&w)).is_none_or(|c| c.arr("queue").is_empty()) && said(&w, &proj(&w)).is_empty());
    sw::notify::notify_pass(&sw::store::tasks::list(Default::default()));
    assert_eq!(task(&id).at("notice").s("event"), "needs you", "the human is told as ever");
}

#[test]
fn a_decision_waits_behind_the_humans_words_and_gives_way_to_them() {
    let w = pilot_world();
    let co = all_rights(&w);
    working(&w);
    let id = w.add("Plan"); plan_ready(&id, "Plan");
    // the human's words wait in the queue (their job has not run): the decision is not put in front of them
    ok(&["coordinator", "tell", "Look at this first", "--project", "proj"]);
    sw::coordinator::decide::pass(&sw::store::tasks::list(Default::default()), &w.socket);
    assert!(decisions(&co)[0].s("why").contains("behind a message"), "{:?}", decisions(&co));
    assert_eq!(sw::coordinator::state::get(&co).unwrap().arr("queue").len(), 1);
    drain();
    assert_eq!(prompts_of(&w, &co).len(), 1);
    end_turn(&w, &co);
    // queued, not typed yet: the human's next words take it out of the queue and go first
    sw::coordinator::decide::pass(&sw::store::tasks::list(Default::default()), &w.socket);
    assert_eq!(state_of(&co, &id), "queued");
    ok(&["coordinator", "tell", "And this", "--project", "proj"]);
    assert_eq!(state_of(&co, &id), "pending");
    assert!(sw::coordinator::state::get(&co).unwrap().arr("queue").iter().all(|m| !m.b("decision")));
    drain();
    assert!(prompts_of(&w, &co).last().unwrap().starts_with("And this"), "{:?}", prompts_of(&w, &co));
    end_turn(&w, &co);
    beat(&w);
    assert_eq!(said(&w, &co).len(), 1);
}

#[test]
fn a_turn_that_ends_without_an_action_is_asked_again_a_few_times_and_then_failed_for_the_human() {
    let w = pilot_world();
    let co = all_rights(&w);
    working(&w);
    let id = w.add("Plan"); plan_ready(&id, "Plan");
    for round in 1..=3 {
        beat(&w);
        assert_eq!(said(&w, &co).len(), round, "{:?}", decisions(&co));
        assert_eq!(state_of(&co, &id), "delivered");
        end_turn(&w, &co);
        beat(&w);
        sw::clock::advance(61_000);
    }
    beat(&w);
    assert_eq!(state_of(&co, &id), "failed", "{:?}", decisions(&co));
    assert!(decisions(&co)[0].s("why").contains("left to the human"));
    assert_eq!(said(&w, &co).len(), 3);
    // the task is still waiting for the human, who was told as ever
    assert_eq!(task(&id).s("stage"), "plan");
    sw::notify::notify_pass(&sw::store::tasks::list(Default::default()));
    assert_eq!(task(&id).at("notice").s("event"), "needs you");
}

#[test]
fn pending_and_queued_decisions_survive_a_restart_and_the_task_moving_on_settles_them() {
    let w = pilot_world();
    let co = all_rights(&w);
    working(&w);
    let id = w.add("Plan"); plan_ready(&id, "Plan");
    let tasks = sw::store::tasks::list(Default::default());
    sw::coordinator::decide::pass(&tasks, &w.socket);
    sw::coordinator::decide::pass(&tasks, &w.socket); // the keeper restarted: nothing is entered twice
    assert_eq!(decisions(&co).len(), 1);
    assert_eq!(sw::coordinator::state::get(&co).unwrap().arr("queue").len(), 1);
    drain();
    assert_eq!(said(&w, &co).len(), 1);
    // the human approved it by hand meanwhile: consumed, nothing more is said
    set(&id, |t| { t.put("stage", "starting"); t.obj_mut("plan").put("approvedAt", 1); });
    beat(&w);
    assert_eq!(state_of(&co, &id), "consumed");
    end_turn(&w, &co); beat(&w);
    assert_eq!(said(&w, &co).len(), 1);
}

#[test]
fn a_coordinator_that_cannot_be_started_or_is_out_of_budget_keeps_the_decision_visible_and_is_tried_a_few_times() {
    let w = pilot_world_with(json!({ "budget.tokens": "1k", "budget.reserve": "700", "budget.reviewPercent": 0 }));
    w.script(json!({ "coordinator": [{ "status": "working" }, { "status": "working" }], "worker": [{ "status": "working" }] }));
    // the machine coordinator holds the reserve and a worker the rest: nothing is left for the project coordinator
    ok(&["coordinator", "tell", "Hold the allowance", "--machine"]); drain();
    let t = w.add("Work"); delegate(&t); assert_eq!(settle(&t).s("stage"), "working");
    let co = all_rights(&w);
    let id = w.add("Plan"); plan_ready(&id, "Plan");
    beat(&w);
    assert!(said(&w, &co).is_empty());
    for _ in 0..4 { sw::clock::advance(61_000); beat(&w); }
    let d = decisions(&co);
    assert_eq!(d[0].s("state"), "failed", "{d:?}");
    assert!(d[0].s("why").contains("budget") && d[0].s("why").contains("human"), "{}", d[0].s("why"));
}

#[test]
fn decisions_that_come_while_one_waits_untyped_join_its_message_and_none_is_lost() {
    let w = pilot_world();
    let co = all_rights(&w);
    working(&w);
    let (a, b) = (w.add("A"), w.add("B"));
    plan_ready(&a, "Plan A");
    let pass = || sw::coordinator::decide::pass(&sw::store::tasks::list(Default::default()), &w.socket);
    pass();
    delivery_ready(&b, "c9");
    pass();
    let queue = sw::coordinator::state::get(&co).unwrap().arr("queue").to_vec();
    assert_eq!(queue.len(), 1, "one message at most: {queue:?}");
    assert!(queue[0].s("text").contains(&a) && queue[0].s("text").contains(&b));
    assert_eq!(decisions(&co).iter().filter(|i| i.s("state") == "queued" && i.s("msg") == queue[0].s("id")).count(), 2);
    drain();
    assert_eq!(said(&w, &co).len(), 1);
    assert_eq!((state_of(&co, &a), state_of(&co, &b)), ("delivered".into(), "delivered".into()));
}

#[test]
fn a_queued_decision_is_not_typed_into_a_turn_under_way_and_goes_in_when_it_is_at_rest() {
    let w = pilot_world();
    let co = all_rights(&w);
    working(&w);
    let id = w.add("Plan"); plan_ready(&id, "Plan");
    // queued at rest; the human starts a turn of their own in the terminal before the pump types it
    sw::coordinator::decide::pass(&sw::store::tasks::list(Default::default()), &w.socket);
    assert_eq!(state_of(&co, &id), "queued");
    drain(); // starts the coordinator and types it: first turn is the decision's
    end_turn(&w, &co);
    ok(&["coordinator", "tell", "Another", "--project", "proj"]); drain();
    end_turn(&w, &co);
    let other = w.add("Other"); plan_ready(&other, "Plan 2");
    sw::clock::advance(61_000);
    sw::coordinator::decide::pass(&sw::store::tasks::list(Default::default()), &w.socket);
    assert_eq!(state_of(&co, &other), "queued");
    busy(&w, &co);
    let before = prompts_of(&w, &co).len();
    drain();
    assert_eq!(prompts_of(&w, &co).len(), before, "nothing typed into a turn under way");
    assert_eq!(state_of(&co, &other), "queued");
    assert!(sw::coordinator::decide_turn::decision_turn(&co).is_none());
    end_turn(&w, &co);
    sw::coordinator::requests::kick(&co); drain();
    assert_eq!(prompts_of(&w, &co).len(), before + 1);
    assert_eq!(state_of(&co, &other), "delivered");
}

#[test]
fn a_decision_queued_before_coordinator_access_became_ask_is_taken_back_with_its_reason() {
    let w = pilot_world();
    let co = all_rights(&w);
    working(&w);
    let id = w.add("Plan"); plan_ready(&id, "Plan");
    let pass = || sw::coordinator::decide::pass(&sw::store::tasks::list(Default::default()), &w.socket);
    pass();
    assert_eq!(state_of(&co, &id), "queued");
    ok(&["set", "coordinator.access", "ask", "--project-coordinator", "proj"]);
    pass();
    assert_eq!(state_of(&co, &id), "pending");
    assert!(decisions(&co)[0].s("why").contains("asks before it acts"), "{:?}", decisions(&co));
    assert!(sw::coordinator::state::get(&co).unwrap().arr("queue").is_empty());
}
