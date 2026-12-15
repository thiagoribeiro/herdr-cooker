//! A step's launch recovered from what is on disk and what Herdr says: a row existing is not an agent living; a crash at
//! each boundary of a launch makes no second row, pane or agent; an agent is gone only on evidence, else the step is unknown
//! and its unit stays held. The unit's place is prepared and declared, and is the same for every step of it.
use crate::common;
use common::step::*;
use common::*;
use serde_json::json;
use sw::exec::launch::{claim_launch, Evidence, claim_launch as claim};
use sw::exec::status::{ProofKind, Status};
use sw::json::*;
use sw::step::{evidence, mark, settle, start};

fn pending() -> usize { sw::runner::JOBS.with(|j| j.borrow().len()) }
fn rows_of(r: &sw::exec::ids::Ref) -> usize { sw::store::tasks::list(Default::default()).iter().filter(|t| mark::of(t).is_some_and(|m| m.at == *r)).count() }
/// A step whose agent is at work (its turn never ends), settled to `running`.
fn working(w: &World, name: &str, u: &sw::exec::record::Unit) -> (sw::exec::ids::Ref, String) {
    let s = planned(u, name, &[]);
    w.script(json!({ "worker": [{ "status": "working" }] }));
    let id = start(w, &s.at());
    settle_row(&id);
    (s.at(), id)
}
fn settle_row(id: &str) -> Obj { common::settle(id) }
fn is_proof(e: Evidence, k: ProofKind) -> bool { matches!(e, Evidence::Ended(p) if p.kind == k) }

#[test]
fn a_row_with_no_agent_is_not_live_and_a_step_is_running_only_when_herdr_shows_its_agent() {
    let w = world();
    let u = unit(&w, "u1");
    let s = planned(&u, "plan", &[]);
    let c = claim(&s.at()).unwrap();
    let row = start::make_row(&w.root, &s, &c, "Do it.").unwrap();
    assert!(matches!(evidence::of(&row, Status::Launching), Evidence::Nothing));
    // Queued: the agent is asked for as for any task; the step is still launching, with nothing against it.
    let after = settle::reconcile(&s.at()).unwrap();
    assert_eq!((after.status, after.session.clone()), (Status::Launching, None));
    assert_eq!((rows_of(&s.at()), pending()), (1, 1));
    w.script(json!({ "worker": [{ "status": "working" }] }));
    let t = settle_row(row.s("id"));
    let s = now(&s.at());
    assert_eq!((s.status, s.session.as_deref(), t.s("stage")), (Status::Running, Some(row.s("id")), "working"), "{}", t.at("failure"));
}

#[test]
fn a_crash_at_each_boundary_of_a_launch_makes_no_second_row_pane_or_agent() {
    let w = world();
    let u = unit(&w, "u1");
    // After the claim, before the row: nothing is there, so nothing is known: unknown, and asking again launches nothing.
    let s = planned(&u, "a", &[]);
    claim_launch(&s.at()).unwrap();
    assert_eq!(settle::reconcile(&s.at()).unwrap().status, Status::Unknown);
    assert!(start::start(&w.root, &s.at(), "again").is_err());
    assert_eq!((rows_of(&s.at()), pending(), starts(&w).len()), (0, 0, 0));
    // After the row (made with its mark), before it was queued: reconcile queues that row, once, however often it looks.
    let u = unit(&w, "u2"); // the unit of the step above is held while that one is unknown
    let s = planned(&u, "b", &[]);
    let c = claim(&s.at()).unwrap();
    start::make_row(&w.root, &s, &c, "Do b.").unwrap();
    assert_eq!(start::make_row(&w.root, &s, &c, "Do b.").unwrap().s("stage"), "todo");
    settle::reconcile(&s.at()).unwrap(); settle::reconcile(&s.at()).unwrap();
    assert_eq!((rows_of(&s.at()), pending(), now(&s.at()).status), (1, 1, Status::Launching));
    // After it was queued, before its agent: the job runs once, and the step runs when its agent is seen.
    w.script(json!({ "worker": [{ "status": "working" }] }));
    let id = mark::row_of(&s.at()).unwrap().t("id");
    let t = settle_row(&id);
    assert_eq!((now(&s.at()).status, starts(&w).len(), rows_of(&s.at())), (Status::Running, 1, 1), "{}", t.at("failure"));
    // The agent is up and the record is not told: Herdr's word alone, with the row, says live.
    assert!(matches!(evidence::of(&mark::row_of(&s.at()).unwrap(), Status::Launching), Evidence::Live(x) if x == id));
    // Looking again, from any state, starts nothing.
    settle::reconcile(&s.at()).unwrap();
    assert_eq!((starts(&w).len(), pending(), rows_of(&s.at())), (1, 0, 1));
}

#[test]
fn an_agent_is_gone_only_on_evidence_else_the_step_is_unknown_and_its_unit_stays_held() {
    let w = world();
    let u = unit(&w, "u1");
    let (r, id) = working(&w, "a", &u);
    let pane = task(&id).at("link").t("pane");
    let set = |f: &dyn Fn(&mut serde_json::Value)| w.patch(|s| for p in s["panes"].as_array_mut().unwrap() { if p.s("pane_id") == pane { f(p); } });
    let ev = || evidence::of(&task(&id), Status::Running);
    assert!(matches!(ev(), Evidence::Live(_)));
    let agent = w.pane_of(&task(&id))["agent"].clone();
    // The pane holds no agent but something still runs in it: the work may be there.
    set(&|p| { p["agent"] = serde_json::Value::Null; p["busy"] = json!(true); });
    assert!(matches!(ev(), Evidence::Nothing));
    // Another terminal holds the pane's id: whose agent that is, nobody can say.
    set(&|p| { p["busy"] = json!(false); p["terminal_id"] = json!("t-other"); });
    assert!(matches!(ev(), Evidence::Nothing));
    // Nothing but its shell runs in its own pane, no agent: gone.
    set(&|p| { p["terminal_id"] = json!(task(&id).at("link").t("terminal")); });
    assert!(is_proof(ev(), ProofKind::SessionGone));
    // The pane moved (another id, the same terminal): not gone. Closed, with no terminal of it anywhere: gone.
    set(&|p| p["pane_id"] = json!("p-moved"));
    assert!(matches!(ev(), Evidence::Nothing));
    w.patch(|s| s["panes"] = json!([]));
    assert!(is_proof(ev(), ProofKind::SessionGone));
    // Without that evidence a step is unknown, not failed, and holds its unit: no other writing step of it starts.
    set(&|_| ());
    w.patch(|s| s["panes"] = json!([{ "pane_id": pane, "terminal_id": "t-x", "agent": agent, "busy": true, "workspace_id": "w", "tab_id": "t", "cwd": u.worktree }]));
    let s = settle::reconcile(&r).unwrap();
    assert_eq!(s.status, Status::Unknown);
    let next = planned(&u, "b", &[]);
    assert!(claim_launch(&next.at()).unwrap_err().msg.contains("held"), "unit is held");
}

#[test]
fn a_budget_that_refuses_keeps_the_row_queued_with_no_agent_and_the_step_launching() {
    let w = world_with(Opts { repo: true, settings: json!({ "budget.tokens": "1k", "budget.reserve": "700", "budget.reviewPercent": 0 }), ..Default::default() });
    let repo = task(&w.add("Holds the allowance")).t("repo");
    for owner in ["task:holder/1", "task:holder/2"] { sw::budget::acquire(owner, &repo, "agent", Some(0)).unwrap(); } // the whole allowance is held
    let u = unit(&w, "u1");
    let s = planned(&u, "plan", &[]);
    let id = start(&w, &s.at());
    let t = settle_row(&id);
    assert!(starts(&w).is_empty(), "{:?}", starts(&w));
    assert_eq!((t.s("stage"), now(&s.at()).status), ("queued", Status::Launching), "{}", t.s("msg"));
    assert!(t.s("msg").contains("budget") || t.s("msg").contains("Shared"), "{}", t.s("msg"));
    assert!(matches!(evidence::of(&t, Status::Launching), Evidence::Nothing));
}

#[test]
fn a_unit_not_prepared_as_declared_is_refused_before_any_claim_and_prepared_steps_share_its_place() {
    let w = world();
    let u = unit(&w, "u1");
    let refused = |u: &sw::exec::record::Unit, why: &str| {
        let s = planned(u, &format!("x{}", u.id), &[]);
        let e = start::start(&w.root, &s.at(), "p").unwrap_err();
        assert!(e.msg.contains(why), "{}", e.msg);
        assert_eq!((now(&s.at()).status, rows_of(&s.at())), (Status::Planned, 0));
    };
    let mut gone = u.clone(); gone.id = "u2".into(); gone.branch = "work/u2".into(); gone.worktree = format!("{}/none", w.base.display());
    refused(&gone, "is not there");
    let mut own = u.clone(); own.id = "u3".into(); own.branch = "work/u3".into(); own.worktree = w.root_str();
    refused(&own, "own checkout");
    let mut wrong = unit(&w, "u4"); wrong.branch = "work/else".into();
    refused(&wrong, "not on its declared branch");
    let plain = w.base.join("plain"); std::fs::create_dir_all(&plain).unwrap();
    let mut notwt = u.clone(); notwt.id = "u5".into(); notwt.branch = "work/u5".into(); notwt.worktree = plain.display().to_string();
    assert!(start::prepared(&w.root, &notwt).is_err());
    // Two steps, one after the other: the same declared worktree and branch, each in a pane of its own.
    let s1 = planned(&u, "a", &[]);
    w.script(json!({ "worker": [answers(&s1, "approved", &[])] }));
    let t1 = settle_row(&start(&w, &s1.at()));
    let s2 = planned(&u, "b", &[]);
    w.script(json!({ "worker": [answers(&s2, "approved", &[])] }));
    let t2 = settle_row(&start(&w, &s2.at()));
    assert_eq!((now(&s1.at()).status, now(&s2.at()).status), (Status::Completed, Status::Completed), "{}", t2.at("failure"));
    assert_eq!((t1.s("worktree"), t1.s("branch")), (u.worktree.as_str(), u.branch.as_str()));
    assert_eq!((t2.s("worktree"), t2.s("branch")), (u.worktree.as_str(), u.branch.as_str()));
    assert_ne!(t1.at("link").t("pane"), t2.at("link").t("pane"));
    assert_eq!(t1.at("link").t("workspace"), t2.at("link").t("workspace"));
    assert!(!t2.at("link").b("ownsWorkspace") && std::path::Path::new(&u.worktree).exists());
}
