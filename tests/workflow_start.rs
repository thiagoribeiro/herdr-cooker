//! Starting a run: its name is the person's and is kept with every input before anything is made; each effect (snapshot, run, unit,
//! queueing) happens once and is found again by the run's id after a crash; two equal runs are two runs; what is not known stays unknown.
use crate::common;
use common::workflow::*;
use common::step::policy_of;
use common::*;
use sw::json::*;
use serde_json::json;
use sw::workflow::effect::{once, Eff, Recon};
use sw::workflow::{snap::Start, start};

#[test]
fn a_start_keeps_its_inputs_makes_its_unit_and_queues_once_and_asked_again_it_does_nothing_twice() {
    let f = started(json!({}));
    let st = f.st();
    assert_eq!((f.eng.count("enqueue"), st.workflow.as_str(), st.unit.branch.as_str()), (1, "tdd", "cooker/wf-r1"));
    assert!(std::path::Path::new(&st.unit.worktree).join(".git").exists());
    assert_eq!(sw::exec::record::run("r1").unwrap().unwrap().refs.policy_hash, f.policy);
    let again = start::start(&*f.eng, &asked(&f.w, "r1", &f.policy, &f.w.base.join("intent.md"))).unwrap();
    assert_eq!((again.s("state"), f.eng.count("enqueue")), ("queued", 1));
    // another run of the same workflow is another run, with a unit of its own
    let second = start::start(&*f.eng, &asked(&f.w, "r2", &f.policy, &f.w.base.join("intent.md"))).unwrap();
    assert_eq!((second.at("unit").s("branch"), f.eng.count("enqueue")), ("cooker/wf-r2", 2));
    // the same name with other inputs is another thing, refused
    std::fs::write(f.w.base.join("intent2.md"), "Something else.\n").unwrap();
    assert!(start::start(&*f.eng, &asked(&f.w, "r1", &f.policy, &f.w.base.join("intent2.md"))).err().unwrap().msg.contains("other inputs"));
    let other = policy(json!({ "max_rounds": 3 }));
    assert!(start::start(&*f.eng, &asked(&f.w, "r1", &other, &f.w.base.join("intent.md"))).is_err());
    assert_eq!(f.eng.count("enqueue"), 2);
}
#[test]
fn the_policy_is_the_humans_named_by_the_caller_and_must_fit_the_workflow() {
    let w = world();
    catalog(DAG);
    let (eng, i) = (FakeEngine::new(), intent(&w));
    let try_with = |p: &str| start::start(&*eng, &asked(&w, "r1", p, &i)).err().map(|e| e.msg).unwrap_or_default();
    assert!(!try_with(&format!("sha256:{}", "0".repeat(64))).is_empty(), "a policy nobody authorized");
    let good = policy(json!({}));
    sw::exec::policy::revoke(&good).unwrap();
    assert!(try_with(&good).contains("revoked"));
    for (writer, reviewer) in [
        (vec!["claude/opus"], vec!["claude/opus"]),
        (vec!["claude/opus"], vec!["claude/haiku", "claude/opus"]),
        (vec!["claude/opus", "claude/haiku"], vec!["claude/haiku"]),
        (vec!["claude/opus", "claude/sonnet"], vec!["claude/haiku", "claude/sonnet"]),
    ] {
        let overlap = policy_of(json!({
            "implement": { "writes": true, "outputs": ["impl.md"], "agents": writer },
            "review": { "writes": false, "outputs": ["review.md"], "agents": reviewer }
        }), json!({ "max_retries": 1 }));
        let why = try_with(&overlap);
        assert!(why.contains("not the same one"), "{writer:?} overlaps {reviewer:?}: {why}");
    }
    let none = policy_of(json!({ "implement": { "writes": true, "outputs": ["impl.md"] }, "review": { "writes": false, "outputs": ["review.md"] } }), json!({}));
    assert!(try_with(&none).contains("must name an agent"));
    let missing = policy_of(json!({ "implement": { "writes": true, "outputs": ["impl.md"], "agents": ["claude"] } }), json!({}));
    assert!(try_with(&missing).contains("no role `review`"));
    assert_eq!(eng.count("enqueue"), 0);
    assert!(sw::workflow::snap::Start::load("r1").unwrap().is_none(), "nothing was kept for a start that was refused");
}
#[test]
fn a_run_asked_to_stop_is_not_started() {
    let w = world();
    catalog(DAG);
    let (eng, i, p) = (FakeEngine::new(), intent(&w), policy(json!({})));
    sw::exec::cancel::request_run_cancel("r1").unwrap();
    assert!(start::start(&*eng, &asked(&w, "r1", &p, &i)).err().unwrap().msg.contains("asked to stop"));
    assert_eq!(eng.count("enqueue"), 0);
}
#[test]
fn an_enqueue_whose_outcome_is_not_known_is_never_repeated_until_a_person_says_what_is_true() {
    let w = world();
    catalog(DAG);
    let (eng, i, p) = (FakeEngine::new(), intent(&w), policy(json!({})));
    *eng.refuse.borrow_mut() = Some("socket closed".into());
    let v = start::start(&*eng, &asked(&w, "r1", &p, &i)).unwrap();
    assert!(v.s("state").starts_with("unknown") && !v.at("queued").as_bool().unwrap(), "{v}");
    *eng.refuse.borrow_mut() = None;
    // asked again: the holder is this process (alive): busy; a lost holder is looked into, and the engine has no such run: still unknown
    let busy = start::start(&*eng, &asked(&w, "r1", &p, &i)).unwrap();
    assert!(busy.s("state").starts_with("unknown") || busy.s("state") == "starting", "{busy}");
    assert_eq!(eng.count("enqueue"), 0);
    sw::workflow::effect::disown("r1", "start-enqueue").unwrap();
    assert!(start::start(&*eng, &asked(&w, "r1", &p, &i)).unwrap().s("state").starts_with("unknown"));
    assert_eq!(eng.count("enqueue"), 0, "the absence of a receipt repeats nothing");
    // a person says it did not happen: the next start queues it, once
    sw::workflow::control::settle("r1", "start-enqueue", false).unwrap();
    assert_eq!(start::start(&*eng, &asked(&w, "r1", &p, &i)).unwrap().s("state"), "queued");
    assert_eq!(eng.count("enqueue"), 1);
    // …and if the engine does have the run, the lost claim is found by its id and nothing is queued again
    let w2 = (); let _ = w2;
    eng.says("r2", "queued", &[]);
    *eng.refuse.borrow_mut() = Some("cut".into());
    let _ = start::start(&*eng, &asked(&w, "r2", &p, &i));
    *eng.refuse.borrow_mut() = None;
    sw::workflow::effect::disown("r2", "start-enqueue").unwrap();
    assert_eq!(start::start(&*eng, &asked(&w, "r2", &p, &i)).unwrap().s("state"), "queued");
    assert_eq!(eng.count("enqueue"), 1);
}
#[test]
fn a_start_cut_short_between_the_unit_and_its_receipt_adopts_the_unit_and_a_stranger_at_its_place_is_never_built_over() {
    let w = world();
    catalog(DAG);
    let (eng, i, p) = (FakeEngine::new(), intent(&w), policy(json!({})));
    // the engine is down at the end: everything before it is made
    eng.down.set(true);
    let v = start::start(&*eng, &asked(&w, "r1", &p, &i)).unwrap();
    assert!(v.s("state").starts_with("unknown"), "{v}");
    let u = Start::must("r1").unwrap().unit;
    // the crash: the worktree is there, its receipt is not
    std::fs::remove_file(sw::workflow::dir("r1").unwrap().join("effects/start-unit.json")).unwrap();
    sw::workflow::effect::once("r1", "start-unit", &json!({}), || Eff::Unsure("crashed".into()), |_| Recon::NotHappened).unwrap();
    sw::workflow::effect::disown("r1", "start-unit").unwrap();
    eng.down.set(false);
    sw::workflow::effect::settle("r1", "start-enqueue", false, "t").unwrap();
    assert_eq!(start::start(&*eng, &asked(&w, "r1", &p, &i)).unwrap().s("state"), "queued");
    assert_eq!(git(std::path::Path::new(&u.worktree), &["rev-parse", "--abbrev-ref", "HEAD"]), "cooker/wf-r1");
    // a stranger's directory at the place of another run's unit: not touched, not built over, unknown
    let other = start::unit_of(&w.root, "r9");
    std::fs::create_dir_all(&other.worktree).unwrap();
    std::fs::write(std::path::Path::new(&other.worktree).join("mine.txt"), "x").unwrap();
    let e = start::start(&*eng, &asked(&w, "r9", &p, &i)).err().unwrap().msg;
    assert!(e.contains("not known whether") && e.contains("nothing is made over it"), "{e}");
    assert!(std::path::Path::new(&other.worktree).join("mine.txt").exists());
    assert_eq!(eng.count("enqueue"), 1);
}
#[test]
fn many_starts_at_once_of_one_effect_make_it_once() {
    let w = world();
    let _ = &w;
    let made = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    std::fs::create_dir_all(sw::workflow::dir("rx").unwrap()).unwrap();
    let hs: Vec<_> = (0..6).map(|_| { let m = made.clone(); std::thread::spawn(move || once("rx", "one-effect", &json!({}), || { m.fetch_add(1, std::sync::atomic::Ordering::SeqCst); std::thread::sleep(std::time::Duration::from_millis(50)); Eff::Done(json!(1)) }, |_| Recon::NotHappened).unwrap()) }).collect();
    let outs: Vec<_> = hs.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(made.load(std::sync::atomic::Ordering::SeqCst), 1, "{outs:?}");
    assert!(outs.iter().all(|o| matches!(o, sw::workflow::effect::Out::Done(_) | sw::workflow::effect::Out::Busy)), "{outs:?}");
    assert!(matches!(once("rx", "one-effect", &json!({}), || Eff::Done(json!(2)), |_| Recon::NotHappened).unwrap(), sw::workflow::effect::Out::Done(v) if v == json!(1)));
}

#[test]
fn two_first_writers_with_the_same_run_id_must_agree_with_the_kept_intent() {
    let f = started(json!({}));
    let mut first = f.st();
    first.run = "race".into();
    let mut second = first.clone();
    second.files.insert("intent.md".into(), sw::exec::hash::of_bytes(b"another intent"));
    assert!(Start::load("race").unwrap().is_none());
    std::fs::create_dir_all(sw::workflow::dir("race").unwrap()).unwrap();
    let (a, b) = std::thread::scope(|scope| {
        let a = scope.spawn(|| first.keep());
        let b = scope.spawn(|| second.keep());
        (a.join().unwrap(), b.join().unwrap())
    });
    let (kept, refused) = match (a, b) {
        (Ok(kept), Err(refused)) | (Err(refused), Ok(kept)) => (kept, refused),
        both => panic!("{both:?}"),
    };
    assert_eq!(Start::must("race").unwrap(), kept);
    assert!(refused.msg.contains("other inputs"));
}
