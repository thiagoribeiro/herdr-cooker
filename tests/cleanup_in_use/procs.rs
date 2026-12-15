//! A clean-up ends what a task left running from its worktree right before the worktree goes (a dev server handed to
//! init), by a stop's rules: never what runs in another of its panes, which is named on its line for you to end, as is
//! what would not end. Clear does the same; a worktree kept for its work ends nothing; archive ends nothing and names
//! what still runs from the worktree it keeps.
use crate::common;
use common::*;
use serde_json::json;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use sw::actions::{archive, filing, finish_line};
use sw::json::*;

fn sleep_in(dir: &Path) -> Child { Command::new("sleep").arg("60").current_dir(dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap() }
fn ended(c: &mut Child) -> bool { (0..50).any(|_| { if c.try_wait().unwrap().is_some() { return true; } std::thread::sleep(std::time::Duration::from_millis(20)); false }) }
fn running(c: &mut Child) -> bool { c.try_wait().unwrap().is_none() }
fn done_with(c: &mut Child) { let _ = c.kill(); let _ = c.wait(); }
fn real(p: &str) -> String { std::fs::canonicalize(p).unwrap().display().to_string() }

#[test]
fn a_merged_task_s_dev_server_in_its_worktree_is_ended_before_the_worktree_goes_and_nothing_is_kept() {
    let w = world_with(Opts { repo: true, settings: json!({ "review.when": "never" }), ..Default::default() });
    let id = to_approval(&w, "Work");
    let t = task(&id);
    let mut server = sleep_in(Path::new(t.s("worktree"))); // in none of its panes: handed to init, as far as herdr knows
    let mut yours = sleep_in(&w.root); // yours, in your own checkout
    finish_line::approve(&id, None, false).unwrap();
    let c = settle(&id);
    assert_eq!(c.s("stage"), "done", "{}", c.at("failure"));
    assert!(ended(&mut server), "{}", c.s("msg"));
    assert!(!Path::new(t.s("worktree")).exists() && c.b("cleaned") && !c.b("kept") && !c.b("stillRunning"), "{c:?}");
    assert!(c.s("msg").contains(&format!("Ended what it started: sleep 60 (pid {}).", server.id())) && !c.s("msg").contains("Kept:"), "{}", c.s("msg"));
    assert!(running(&mut yours) && !c.s("msg").contains(&format!("pid {})", yours.id())), "{}", c.s("msg"));
    done_with(&mut yours);
}

#[test]
fn clear_ends_it_too_and_what_runs_in_another_of_its_panes_is_left_and_named() {
    let w = world_with(Opts { repo: true, settings: json!({ "review.when": "never" }), ..Default::default() });
    let id = to_approval(&w, "Cleared");
    let t = task(&id);
    let mut server = sleep_in(Path::new(t.s("worktree")));
    let (_, kept, ends) = archive::clear(&id).unwrap();
    assert!(ended(&mut server) && !Path::new(t.s("worktree")).exists(), "{kept:?} {ends:?}");
    assert_eq!(ends.said(), format!("Ended what it started: sleep 60 (pid {}).", server.id()));
    // a pane you split off in its space, whose shell (this test's process) runs a command in its worktree
    w.script(json!({ "worker": [{ "files": { "g.txt": "x\n" }, "commit": "g", "note": "Did it." }] }));
    let id = to_approval(&w, "Yours beside it");
    let t = task(&id);
    let mine = sw::herdr::Herdr::new(None).pane_split(t.at("link").s("pane"), t.s("worktree"), "right", &[]).unwrap().t("pane_id");
    w.patch(|s| { let p = s["panes"].as_array_mut().unwrap().iter_mut().find(|p| p.s("pane_id") == mine).unwrap(); p["shell"] = json!(std::process::id()); });
    let (mut theirs, wt) = (sleep_in(Path::new(t.s("worktree"))), real(t.s("worktree")));
    let (_, _, ends) = archive::clear(&id).unwrap();
    assert!(running(&mut theirs), "{:?}", ends);
    assert_eq!(ends.said(), format!("Still running, end it yourself: sleep 60 (pid {}), in {wt}, from another of its panes.", theirs.id()));
    done_with(&mut theirs);
}

#[test]
fn a_worktree_kept_for_its_uncommitted_changes_ends_nothing_and_archive_names_what_still_runs_from_it() {
    let w = world_with(Opts { repo: true, settings: json!({ "review.when": "never" }), ..Default::default() });
    let id = to_approval(&w, "Kept");
    let t = task(&id);
    std::fs::write(Path::new(t.s("worktree")).join("unsaved.txt"), "x\n").unwrap();
    let mut server = sleep_in(Path::new(t.s("worktree")));
    filing::report(&id, filing::Report { state: "done".into(), ..Default::default() }).unwrap();
    let c = settle(&id);
    assert!(c.arr("kept").iter().any(|k| text(k).contains("uncommitted changes")), "{:?}", c.at("kept"));
    assert!(running(&mut server) && !c.s("msg").contains("Ended") && !c.s("msg").contains("Still running"), "{}", c.s("msg"));
    // archive keeps everything: it ends nothing, and its line names what still runs from the worktree
    let a = archive::archive(&id).unwrap();
    let wt = real(t.s("worktree"));
    assert!(running(&mut server), "{}", a.s("msg"));
    assert!(a.s("msg").contains(&format!("Still running, end it yourself: sleep 60 (pid {}), in {wt}.", server.id())) && !a.s("msg").contains("Ended"), "{}", a.s("msg"));
    assert_eq!(a.at("stillRunning"), &json!([format!("sleep 60 (pid {}), in {wt}", server.id())]));
    assert_eq!(finish_line::details(&id).unwrap().at("stillRunning"), a.at("stillRunning"));
    done_with(&mut server);
}

#[test]
fn what_a_line_says_still_runs_names_only_what_still_does() {
    // archived, restored and archived again: two sentences, and `stillRunning` holds only the last one's (fake pids 2, 3)
    let w = world_with(Opts { repo: true, settings: json!({ "review.when": "never" }), ..Default::default() });
    let id = to_approval(&w, "Kept");
    let msg = "Merged. Still running, end it yourself: sleep 60 (pid 3), in /x; vim (pid 999991), in /x. Still running, end it yourself: node a.js (pid 2), in /x; sleep 600, which would not end.";
    sw::store::tasks::update(&id, |t| { t.put("msg", msg); t.put("stillRunning", json!(["node a.js (pid 2), in /x", "sleep 600, which would not end"])); Ok(sw::store::tasks::Change::Write) }).unwrap();
    let says = || {
        let row = sw::flow::live::board(true).into_iter().find(|r| r.s("id") == id).unwrap();
        let (s, d) = (sw::flow::live::saved(&task(&id)), finish_line::details(&id).unwrap());
        assert!(s.t("msg") == row.t("msg") && d.at("task").t("msg") == row.t("msg") && s.at("stillRunning") == d.at("stillRunning"), "{row:?}");
        (row.t("msg"), d.at("stillRunning").clone())
    };
    assert_eq!(says(), ("Merged. Still running, end it yourself: sleep 60 (pid 3), in /x. Still running, end it yourself: node a.js (pid 2), in /x; sleep 600, which would not end.".into(), json!(["node a.js (pid 2), in /x", "sleep 600, which would not end"])));
    sw::herdr::procs::signal(&json!({ "pid": 3 }), 15);
    assert_eq!(says(), ("Merged. Still running, end it yourself: node a.js (pid 2), in /x; sleep 600, which would not end.".into(), json!(["node a.js (pid 2), in /x", "sleep 600, which would not end"])));
    sw::herdr::procs::signal(&json!({ "pid": 2 }), 15);
    assert_eq!(says(), ("Merged. Still running, end it yourself: sleep 600, which would not end.".into(), json!(["sleep 600, which would not end"])));
    sw::store::tasks::update(&id, |t| { t.put("msg", "Still running, end it yourself: vim (pid 999991), in /x. Merged."); t.put("stillRunning", json!(["vim (pid 999991), in /x"])); Ok(sw::store::tasks::Change::Write) }).unwrap();
    assert_eq!(says(), ("Merged.".into(), Value::Null));
    assert!(task(&id).t("msg").contains("Still running"), "what is saved is left as it was");
}

#[test]
fn a_clear_never_signals_a_runner_marker_that_is_not_the_runner_s_and_names_no_zombie_as_running() {
    let w = world_with(Opts { repo: true, settings: json!({ "review.when": "never" }), ..Default::default() });
    let id = to_approval(&w, "Foreign");
    let mut other = Command::new("sleep").arg("60").spawn().unwrap();
    let mark = |start: Value| json!({ "pid": other.id(), "start": start, "started": sw::clock::now() });
    sw::store::tasks::update(&id, |t| { t.put("runner", mark(json!("l1:not-this-boot:1"))); Ok(sw::store::tasks::Change::Write) }).unwrap();
    let _ = archive::clear(&id);
    assert!(other.try_wait().unwrap().is_none(), "a clear ended a process that is not the runner");
    let _ = other.kill(); let _ = other.wait();
    // A dev server that ended but waits for its parent to read it is no longer named as running.
    let mut zombie = Command::new("sh").args(["-c", "exit 0"]).spawn().unwrap();
    // Bounded: a system that never says "zombie" (macOS: its own process call) must fail this test, not hold the run for ever.
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !matches!(sw::store::procid::inspect(zombie.id() as i64), sw::store::procid::Seen::Info(i) if i.zombie) {
        assert!(std::time::Instant::now() < end, "the ended child is never seen as a zombie (pid {})", zombie.id());
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    w.script(json!({ "worker": [{ "files": { "g.txt": "x\n" }, "commit": "g", "note": "Did it." }] }));
    let id = to_approval(&w, "Zombie");
    let msg = format!("Merged. Still running, end it yourself: sh (pid {}), in /x.", zombie.id());
    sw::store::tasks::update(&id, |t| { t.put("msg", msg.as_str()); t.put("stillRunning", json!([format!("sh (pid {}), in /x", zombie.id())])); Ok(sw::store::tasks::Change::Write) }).unwrap();
    let row = sw::flow::live::board(true).into_iter().find(|r| r.s("id") == id).unwrap();
    assert_eq!(row.t("msg"), "Merged.", "{row:?}");
    zombie.wait().unwrap();
}
