//! The window between making a step's pane and saving its link: the pane carries the launch's token from its creation, its row
//! saves an intent first, and a row with an intent and no link finds that one pane again or stays unknown: nothing found, several,
//! or one that cannot be read is no proof that nothing was made, so no second pane is ever made.
use crate::common;
use common::step::*;
use common::*;
use serde_json::json;
use sw::exec::launch::claim_launch;
use sw::exec::status::Status;
use sw::json::*;
use sw::step::{mark, settle, start, window};

fn panes(w: &World) -> Vec<Value> { w.state().arr("panes").to_vec() }
fn splits(w: &World) -> usize { calls(w).iter().filter(|c| c.starts_with("pane split")).count() }

#[test]
fn a_step_pane_is_made_with_the_launch_token_and_its_intent_is_over_once_the_link_is_saved() {
    let w = world();
    let u = unit(&w, "u1");
    let (r, id) = working(&w, "a", &u);
    let t = task(&id);
    let claim = now(&r).claim.unwrap();
    let mine: Vec<Value> = panes(&w).into_iter().filter(|p| p.at("env").s(window::ENV) == claim).collect();
    assert_eq!((mine.len(), mine[0].s("pane_id")), (1, t.at("link").s("pane")));
    assert!(!t.b("paneIntent") && splits(&w) == 1, "{t:?}");
    assert!(panes(&w).iter().any(|p| p.s("pane_id") == "w1:p1" && p.at("env").s(window::ENV).is_empty()), "the unit's root pane is nobody's but the unit's");
}

#[test]
fn a_pane_made_before_its_link_was_saved_is_taken_not_made_again() {
    let w = world();
    let u = unit(&w, "u1");
    let s = planned(&u, "a", &[]);
    let c = claim_launch(&s.at()).unwrap();
    let row = start::make_row(&w.root, &s, &c, "Do it.").unwrap();
    let id = row.t("id");
    // The job split the pane (with the token) and died before the link was saved.
    w.patch(|st| { st["workspaces"] = json!([{ "workspace_id": "w1", "label": "u" }]); st["panes"] = json!([{ "pane_id": "w1:p1", "workspace_id": "w1", "tab_id": "w1:t1", "terminal_id": "t1", "cwd": u.worktree, "env": {} }, { "pane_id": "w1:p2", "workspace_id": "w1", "tab_id": "w1:t1", "terminal_id": "t2", "cwd": u.worktree, "env": { window::ENV: c.token } }]); });
    sw::store::tasks::update_wait(&id, 1000, |t| { t.put("paneIntent", json!({ "workspace": "w1" })); t.put("stage", "failed"); Ok(sw::store::tasks::Change::Write) }).unwrap();
    let t = window::adopt(&task(&id)).unwrap();
    assert_eq!((t.at("link").s("pane"), t.b("paneIntent")), ("w1:p2", false));
    assert_eq!(splits(&w), 0);
}

#[test]
fn an_intent_with_no_pane_found_or_several_or_one_unreadable_leaves_the_step_unknown_and_makes_no_second_pane() {
    let w = world();
    let u = unit(&w, "u1");
    let s = planned(&u, "a", &[]);
    let c = claim_launch(&s.at()).unwrap();
    let row = start::make_row(&w.root, &s, &c, "Do it.").unwrap();
    let id = row.t("id");
    let root = json!({ "pane_id": "w1:p1", "workspace_id": "w1", "tab_id": "w1:t1", "terminal_id": "t1", "cwd": u.worktree, "env": {} });
    let own = |n: u32| json!({ "pane_id": format!("w1:p{n}"), "workspace_id": "w1", "tab_id": "w1:t1", "terminal_id": format!("t{n}"), "cwd": u.worktree, "env": { window::ENV: c.token } });
    w.patch(|st| { st["workspaces"] = json!([{ "workspace_id": "w1", "label": "u" }]); st["panes"] = json!([root]); });
    sw::store::tasks::update_wait(&id, 1000, |t| { t.put("paneIntent", json!({ "workspace": "w1" })); t.put("stage", "failed"); Ok(sw::store::tasks::Change::Write) }).unwrap();
    let unknown = || { let st = settle::reconcile(&s.at()).unwrap(); assert_eq!((st.status, splits(&w), task(&id).at("link").b("pane")), (Status::Unknown, 0, false), "{:?}", task(&id).at("failure")); };
    unknown(); // none: an empty list does not prove that nothing was made
    w.patch(|st| st["panes"] = json!([root, own(2), own(3)]));
    unknown(); // two carry its token
    w.patch(|st| { st["panes"] = json!([root, own(2)]); st["envUnreadable"] = json!(true); });
    unknown(); // its environment cannot be read
    // The same row asked to start again, with an intent saved, finds the situation unsure and splits nothing.
    assert!(matches!(window::find(&sw::flow::task::h(&task(&id)), "w1", &c.token).unwrap(), window::Found::Unsure(_)));
    // And one the intent never reached is a start that failed before any pane: not a doubt.
    sw::store::tasks::update_wait(&id, 1000, |t| { t.put("paneIntent", Value::Null); Ok(sw::store::tasks::Change::Write) }).unwrap();
    assert!(mark::of(&task(&id)).is_some());
    let st = settle::reconcile(&s.at()).unwrap();
    assert_eq!(st.status, Status::Failed, "no pane could have been made");
}
