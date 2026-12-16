//! A run's token cap rides on the shared ledger's own reservations, tied to the run in the write that reserves: two launches never get the
//! last balance, a replay reserves nothing twice, what is unknown stays unknown, and a run out of tokens starts nothing more.
use crate::common;
use common::step::*;
use common::*;
use serde_json::json;
use sw::budget::ledger::Tie;
use sw::exec::record::{Spec, Unit};
use sw::json::*;
use sw::policy::spend;

fn policy(cap: u64) -> String { authorized(json!({ "schema_version": 1, "max_tokens": cap, "roles": { "work": { "writes": true } } })) }
fn spec_of(u: &Unit) -> Spec { Spec { role: "work".into(), unit: u.clone(), writes: true, params: json!({}), inputs: vec![], outputs: vec![] } }
fn run_world() -> World { world_with(Opts { repo: true, settings: json!({ "budget.reserve": "1k" }), ..Default::default() }) } // no human cap: the run's alone
fn owners_of_run() -> Vec<(String, Obj)> {
    sw::budget::status().unwrap().at("owners").as_object().unwrap().iter().filter(|(_, o)| o.at("tie").s("run") == "r1").map(|(k, o)| (k.clone(), o.as_object().unwrap().clone())).collect()
}

#[test]
fn two_launches_of_a_run_never_get_its_last_balance_and_a_replay_reserves_nothing_twice() {
    let w = run_world();
    let (u1, u2) = (unit(&w, "u1"), unit(&w, "u2"));
    let h = policy(1000);
    let (a, b) = (planned_under(&h, "a", spec_of(&u1)), planned_under(&h, "b", spec_of(&u2)));
    w.script(json!({ "worker": [{ "status": "working" }] }));
    let ra = start(&w, &a.at());
    let ta = settle_row(&ra);
    assert_eq!(ta.s("stage"), "working", "{}", ta.s("msg"));
    // The whole cap is reserved by the first: the second waits, queued, with no agent.
    let rb = start(&w, &b.at());
    let tb = settle_row(&rb);
    assert_eq!(tb.s("stage"), "queued", "{}", tb.s("msg"));
    assert!(tb.s("msg").contains("run's token cap"), "{}", tb.s("msg"));
    let owners = owners_of_run();
    assert_eq!(owners.iter().map(|(_, o)| o.i("held")).sum::<i64>(), 1000);
    assert_eq!(owners.iter().find(|(k, _)| *k == format!("task:{ra}")).unwrap().1.at("tie").s("at"), "a/0-1", "tied to its run, step and attempt");
    // Asked again (a crash and a replay): the same owner keeps the same hold.
    sw::budget::admission::task(&sw::store::tasks::get(&ra).unwrap(), "agent").unwrap();
    assert_eq!(owners_of_run().iter().map(|(_, o)| o.i("held")).sum::<i64>(), 1000);
    // Its end gives the balance back, counted once: from the owner's observed total.
    sw::budget::observe(&format!("task:{ra}"), &repo_name(&w), Some(400), true).unwrap();
    assert_eq!(spend::used("r1"), Some(400));
    sw::budget::admission::task(&sw::store::tasks::get(&rb).unwrap(), "agent").unwrap();
    assert_eq!(spend::used("r1"), Some(400), "reserving is not using");
}
#[test]
fn a_thread_race_for_the_last_balance_has_one_winner() {
    let w = run_world();
    let _ = &w;
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(4));
    let handles: Vec<_> = (0..4).map(|i| { let b = barrier.clone(); std::thread::spawn(move || {
        b.wait();
        let tie = Tie { run: "r1".into(), at: format!("s{i}/0-1"), cap: Some(1000) };
        sw::budget::acquire_tied(&format!("task:race/{i}"), "proj", "agent", Some(0), &json!(null), Some(&tie)).is_ok()
    }) }).collect();
    let won = handles.into_iter().map(|h| h.join().unwrap()).filter(|ok| *ok).count();
    assert_eq!(won, 1, "the reserve is the whole cap: one launch holds it");
    assert_eq!(owners_of_run().iter().map(|(_, o)| o.i("held")).sum::<i64>(), 1000);
}
#[test]
fn parallel_launches_hold_at_most_the_cap_together_and_a_call_in_flight_over_its_hold_is_counted_for_the_next() {
    let w = run_world();
    let repo = repo_name(&w);
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(6));
    let handles: Vec<_> = (0..6).map(|i| { let (b, repo) = (barrier.clone(), repo.clone()); std::thread::spawn(move || {
        b.wait();
        let tie = Tie { run: "r1".into(), at: format!("s{i}/0-1"), cap: Some(2500) };
        sw::budget::acquire_tied(&format!("task:flight/{i}"), &repo, "agent", Some(0), &json!(null), Some(&tie)).is_ok()
    }) }).collect();
    let won = handles.into_iter().map(|h| h.join().unwrap()).filter(|ok| *ok).count();
    let held = |o: &[(String, Obj)]| o.iter().map(|(_, o)| o.i("held")).sum::<i64>();
    let owners = owners_of_run();
    assert_eq!((won, held(&owners)), (3, 2500), "1000 + 1000 + 500 promised to three, never more than the cap together, however many ask at once");
    // One of them, in flight, uses more than it held (the one overshoot there is: up to one reserve): the next launch finds that counted, and waits.
    let first = owners.iter().find(|(_, o)| o.i("held") == 1000).unwrap().0.clone();
    sw::budget::observe(&first, &repo, Some(1800), true).unwrap();
    assert_eq!(spend::used("r1"), Some(1800));
    let tie = Tie { run: "r1".into(), at: "late/0-1".into(), cap: Some(2500) };
    assert!(sw::budget::acquire_tied("task:flight/late", &repo, "agent", Some(0), &json!(null), Some(&tie)).is_err(), "nothing left to promise");
}
#[test]
fn what_is_unknown_stays_unknown_and_a_run_out_of_tokens_starts_nothing_more() {
    let w = run_world();
    let u1 = unit(&w, "u1");
    let h = policy(1000);
    let repo = repo_name(&w);
    let tie = |n: &str| Tie { run: "r1".into(), at: format!("{n}/0-1"), cap: Some(1000) };
    // An owner of the run whose usage was never read: the run's usage is unknown, never zero.
    sw::budget::acquire_tied("task:x/1", &repo, "agent", Some(0), &json!(null), Some(&tie("x"))).unwrap();
    sw::budget::observe("task:x/1", &repo, None, true).unwrap();
    assert!(spend::check("r1", Some(1000)).unwrap_err().contains("unknown"), "{:?}", spend::check("r1", Some(1000)));
    assert_eq!(spend::used("r1"), None);
    let a = planned_under(&h, "a", spec_of(&u1));
    assert!(sw::step::start::start(&w.root, &a.at(), "go").unwrap_err().msg.contains("unknown"));
    assert_eq!((now(&a.at()).status, rows_of(&a.at())), (sw::exec::status::Status::Planned, 0), "refused before the claim");
    // Reconciled, and the cap used up: nothing more starts, and what follows says stop.
    sw::budget::settle_confirmed("task:x/1", 1000, true).unwrap();
    assert!(spend::check("r1", Some(1000)).unwrap_err().contains("used up"));
    assert!(sw::step::start::start(&w.root, &a.at(), "go").unwrap_err().msg.contains("token cap"));
    assert_eq!(spend::check("r1", None), Ok(()), "no cap, nothing to say");
}
