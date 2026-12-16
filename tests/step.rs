//! A step run by an agent: its session is the task's own and stays visible, its turn ends in a result of its own attempt and
//! published outputs, and nothing is committed, pushed, opened, reviewed or merged. Technically done is not approved.
use crate::common;
use common::step::*;
use common::*;
use serde_json::json;
use sw::json::*;
use sw::exec::finish::barrier;
use sw::exec::status::{Outcome, Status};

#[test]
fn a_step_runs_in_a_visible_session_and_ends_with_its_result_and_outputs_and_delivers_nothing() {
    let w = world();
    let u = unit(&w, "u1");
    let before = head(&u);
    let s = planned(&u, "plan", &["plan.md"]);
    w.script(json!({ "worker": [answers(&s, "approved", &[("plan.md", "# The plan\n")])] }));
    let id = start(&w, &s.at());
    let t = settle(&id);
    // Its agent ran in a pane of its own, made with the launch's token; the step is over, so only that pane is closed (the unit's root pane stays).
    assert!(agent_of(&w, t.at("link").s("pane")).is_null() && w.state().arr("panes").iter().any(|p| p.s("pane_id") == "w1:p1"), "{t:?}");
    let now = now(&s.at());
    assert_eq!((now.status, now.outcome, now.session.as_deref()), (Status::Completed, Some(Outcome::Approved), Some(id.as_str())), "{}", t.s("msg"));
    assert_eq!(now.outputs.len(), 1);
    assert!(barrier(&now).is_ok(), "{:?}", barrier(&now));
    // The row is over, and nothing was delivered: no commit, no PR or merge call, the unit's worktree is still there.
    assert_eq!((t.s("stage"), t.s("worktree"), t.s("branch")), ("done", u.worktree.as_str(), u.branch.as_str()), "{}", t.at("failure"));
    assert_eq!(head(&u), before);
    assert!(gh_log(&w).is_empty(), "{}", gh_log(&w));
    assert!(std::path::Path::new(&u.worktree).exists());
    assert!(t.at("pr").is_null() && t.at("reviews").as_array().map(|a| a.is_empty()).unwrap_or(true), "{t:?}");
}

#[test]
fn changes_required_is_a_finished_step_and_never_an_approval() {
    let w = world();
    let u = unit(&w, "u1");
    let s = planned(&u, "review", &[]);
    w.script(json!({ "worker": [answers(&s, "changes_required", &[])] }));
    let id = start(&w, &s.at());
    settle(&id);
    let now = now(&s.at());
    assert_eq!((now.status, now.outcome), (Status::Completed, Some(Outcome::ChangesRequired)));
    assert!(barrier(&now).unwrap_err().contains("not approved"));
}
