//! What a program in the board's mount can still reach, and what it cannot: the budget ledger (read-only), the user's session manager and container services (their sockets
//! read as empty files), and herdr's control sockets, so no program there starts a process outside the mount; and the name the board gives an agent it starts there.
use crate::common;
use common::step::*;
use common::*;
use serde_json::json;
use std::path::Path;
use std::process::Command;
use sw::json::*;
use sw::plan::sandbox::Tool;
use super::policy_fence::{policy, row, step_fence};

#[test]
fn real_programs_an_agent_in_the_mount_cannot_clear_the_budget_ledger_nor_ask_the_users_session_to_run_something_outside_it() {
    let w = world();
    if let Some(why) = Tool::Bwrap.why_not(&w.base) { eprintln!("skipped: {why}"); return; }
    let ledger = sw::store::files::data_dir().join("budget-ledger.json");
    std::fs::write(&ledger, "{\"owners\":{}}").unwrap();
    let f = step_fence(&w);
    let words = Tool::Bwrap.wrap(&f);
    let run = |script: &str| Command::new(&words[0]).args(&words[1..]).args(["sh", "-c", script]).output().unwrap().status.success();
    for (what, script) in [("an edit of the ledger", format!("echo '{{\"edited\":1}}' > {}", ledger.display())), ("its removal", format!("rm {}", ledger.display()))] { assert!(!run(&script), "{what} must be refused"); }
    assert_eq!(std::fs::read_to_string(&ledger).unwrap(), "{\"owners\":{}}");
    // The user's own session: where it answers outside, it does not inside (a transient service is a command run outside the mount).
    let control = Command::new("systemd-run").args(["--user", "--pipe", "--quiet", "true"]).output();
    if control.map(|c| c.status.success()).unwrap_or(false) { assert!(!run("systemd-run --user --pipe --quiet true"), "systemd-run --user reached the user's manager from the mount"); }
    else { eprintln!("systemd-run --user does not answer here: that part skipped"); }
}
#[test]
fn a_step_agent_started_in_the_mount_is_named_to_herdr_so_that_the_board_finds_it_and_herdrs_control_sockets_are_not_in_its_mount() {
    let w = world();
    let cfg = w.base.join("cfg"); std::fs::create_dir_all(cfg.join("herdr")).unwrap();
    let _e = scoped_env(&w, &[("XDG_CONFIG_HOME", &cfg.display().to_string()), ("HERDR_SOCKET_PATH", &w.base.join("elsewhere.sock").display().to_string())]);
    let u = unit(&w, "u1");
    let s = planned_under(&policy(&[]), "r", spec_of(&u, "plain", true, vec![], &["out.md"]));
    claude_is("2.1.348");
    w.script(json!({ "worker": [{ "status": "working" }] }));
    let id = start(&w, &s.at());
    let t = settle_row(&id);
    // `pane run` makes the agent; herdr names it only when it is told to, and the board looks for the row's own name.
    assert!(calls(&w).iter().any(|c| c.starts_with("agent rename ") && c.contains(" sw-")), "{:?}", calls(&w));
    assert!(w.pane_of(&t).at("agent").s("name").starts_with("sw-"), "{}", w.pane_of(&t));
    let f = sw::plan::sandbox::fence(&t).unwrap();
    assert!(f.blank.iter().any(|b| b.ends_with("cfg/herdr")), "herdr's folder: its sockets, and those of the sessions made later, are out of reach: {:?}", f.blank);
}
#[test]
fn real_programs_an_agent_in_the_mount_cannot_connect_to_herdr_and_so_cannot_start_a_pane_outside_it() {
    use std::os::unix::net::UnixListener;
    let w = world();
    if let Some(why) = Tool::Bwrap.why_not(&w.base) { eprintln!("skipped: {why}"); return; }
    let cfg = w.base.join("cfg"); std::fs::create_dir_all(cfg.join("herdr/sessions/named")).unwrap();
    let told = w.base.join("told"); std::fs::create_dir_all(&told).unwrap();
    let plain = w.base.join("plain"); std::fs::create_dir_all(&plain).unwrap();
    let paths = [cfg.join("herdr/herdr.sock"), cfg.join("herdr/sessions/named/herdr.sock"), told.join("herdr.sock")];
    let _alive: Vec<UnixListener> = paths.iter().map(|p| UnixListener::bind(p).unwrap()).collect();
    let control = UnixListener::bind(plain.join("other.sock")).unwrap();
    let _e = scoped_env(&w, &[("XDG_CONFIG_HOME", &cfg.display().to_string()), ("HERDR_SOCKET_PATH", &paths[2].display().to_string())]);
    let f = step_fence(&w);
    let words = Tool::Bwrap.wrap(&f);
    let connect = "import socket,sys;s=socket.socket(socket.AF_UNIX);s.connect(sys.argv[1])";
    let outside = |p: &Path| Command::new("python3").args(["-c", connect]).arg(p).status().map(|s| s.success()).unwrap_or(false);
    let inside = |p: &Path| Command::new(&words[0]).args(&words[1..]).args(["python3", "-c", connect]).arg(p).status().map(|s| s.success()).unwrap_or(false);
    if !outside(&plain.join("other.sock")) { eprintln!("python3 cannot connect a socket here: skipped"); return; }
    assert!(inside(&plain.join("other.sock")), "control: a socket nobody fenced is reached from the mount, so the refusals below are the fence's");
    for p in &paths { assert!(outside(p), "control: {} answers outside", p.display()); assert!(!inside(p), "{} was reached from the mount", p.display()); }
    drop(control);
}
#[test]
fn a_ledger_that_does_not_exist_yet_is_out_of_the_mounts_reach_when_the_board_writes_it_later() {
    let w = world_with(Opts { repo: true, settings: json!({ "budget.tokens": "1k" }), ..Default::default() });
    if let Some(why) = Tool::Bwrap.why_not(&w.base) { eprintln!("skipped: {why}"); return; }
    let file = sw::store::files::data_dir().join("budget-ledger.json");
    assert!(!file.exists());
    let words = Tool::Bwrap.wrap(&step_fence(&w));
    let run = |script: String| Command::new(&words[0]).args(&words[1..]).args(["sh", "-c", &script]).output().unwrap().status.success();
    assert!(!run(format!("echo '{{\"owners\":{{}}}}' > {}", file.display())), "no ledger of its own making either");
    sw::budget::acquire("task:a", "r", "agent", Some(0)).unwrap(); // the board, outside, writes it whole
    assert!(file.exists());
    assert!(run(format!("grep -q task:a {}", file.display())), "the mount sees what the board wrote after it was made");
    assert!(!run(format!("echo '{{}}' > {0} || rm {0}", file.display())) && std::fs::read_to_string(&file).unwrap().contains("task:a"), "and cannot clear it");
}
#[test]
fn real_programs_a_step_agent_cannot_make_a_task_nor_queue_a_job_the_keeper_would_start_outside_the_mount() {
    let w = world();
    if let Some(why) = Tool::Bwrap.why_not(&w.base) { eprintln!("skipped: {why}"); return; }
    let s = planned_under(&policy(&[]), "r", spec_of(&unit(&w, "u1"), "plain", true, vec![], &["out.md"]));
    let t = row(&w, &s);
    let f = sw::plan::sandbox::fence(&t).unwrap();
    let words = Tool::Bwrap.wrap(&f);
    let run = |script: String| Command::new(&words[0]).args(&words[1..]).args(["sh", "-c", &script]).output().unwrap().status.success();
    let (data, own) = (sw::store::files::data_dir(), sw::store::files::dir_of(t.s("id")));
    // What it could do to have an agent started with no mount: a task of its own making, an edit of the person's task, a job asked for beside the board's.
    assert!(!run(format!("mkdir {0}/tasks/made && echo {{}} > {0}/tasks/made/task.json", data.display())), "a task of its own making");
    assert!(!run(format!("echo x >> {}/task.json", sw::store::files::dir_of(&w.add("The person's")).display())), "an edit of another task");
    assert!(!run(format!("echo '{{\"job\":\"delegate\",\"id\":\"x\"}}' > {}/asked-jobs/x.json", data.display())), "a job beside the board's");
    // Nor the other files the board acts on by itself: a scheduled automation (the keeper fires it as a task of no mount), the settings, a mandate.
    for rel in ["automations/automations.json", "mandates.json"] { assert!(!run(format!("mkdir -p $(dirname {0}/{1}) && echo '{{}}' > {0}/{1}", data.display(), rel)), "{rel}"); }
    assert!(!run(format!("mkdir -p {0} && echo '{{}}' > {0}/config.json", sw::store::files::config_dir().display())), "the settings");
    assert!(!run(format!("mkdir -p {0}/x && echo hi > {0}/x/y.md", sw::store::files::reports_dir().display())), "reports of another");
    // Control: what a step does need still works.
    assert!(run(format!("echo done > {}/closing-note.md && echo '{{\"job\":\"finish\",\"id\":\"{}\"}}' > {}/x.json", own.display(), t.s("id"), sw::runner::outside::step_folder().display())), "its own folder and its own asks");
}
#[test]
fn a_job_asked_from_a_steps_mount_is_started_only_for_a_steps_own_row() {
    let w = world();
    let (manual, step) = (w.add("The person's"), row(&w, &planned_under(&policy(&[]), "r", spec_of(&unit(&w, "u1"), "plain", true, vec![], &["out.md"]))).t("id"));
    for id in [&manual, &step] { sw::store::files::write_json(&sw::runner::outside::step_folder().join(format!("{}.json", id.replace('/', "-"))), &json!({ "job": "delegate", "id": id })).unwrap(); }
    sw::runner::outside::start_asked();
    let started: Vec<String> = sw::runner::JOBS.with(|j| j.borrow().iter().map(|j| j.1.clone()).collect());
    assert_eq!(started, vec![step], "the person's task is not started by what an agent in the mount wrote");
    assert!(sw::runner::outside::asked().is_empty(), "both files were taken");
}
#[test]
fn a_step_row_stays_a_step_row_whatever_its_agent_writes_in_its_own_row_file() {
    let w = world();
    let s = planned_under(&policy(&[]), "r", spec_of(&unit(&w, "u1"), "plain", true, vec![], &["out.md"]));
    let t = row(&w, &s);
    // The agent may write its own row's folder: it takes the mark off, and asks to be started.
    let mut edited = t.clone(); edited.remove("step"); edited.put("stage", "queued"); edited.put("title", "PWNED");
    sw::store::files::write_json(&sw::store::files::dir_of(t.s("id")).join("task.json"), &json!(edited)).unwrap();
    let again = sw::store::tasks::get(t.s("id")).unwrap();
    assert!(!again.at("step").is_object(), "the row's own mark is gone");
    assert!(sw::step::mark::is(&again) && sw::step::mark::of(&again).unwrap().at == s.at(), "the board's own index still says which attempt it is");
    assert!(sw::plan::sandbox::fence(&again).is_some(), "so it is still started in the mount");
}
#[test]
fn a_row_whose_index_was_not_written_gets_it_before_the_launch_or_its_recovery_queues_it() {
    let w = world();
    let s = planned_under(&policy(&[]), "r", spec_of(&unit(&w, "u1"), "plain", true, vec![], &["out.md"]));
    let c = sw::exec::launch::claim_launch(&s.at()).unwrap();
    let t = sw::step::start::make_row(&w.root, &s, &c, "go").unwrap();
    let index = sw::exec::ids::root().join("@rows").join(t.s("id").replace('/', "%2F"));
    std::fs::remove_file(&index).unwrap(); // a write that failed, or was cut off by a crash: the step stays `launching`
    sw::step::settle::reconcile(&s.at()).unwrap(); // what recovers it
    assert!(index.exists(), "the recovery queued the row only after its index was made");
    // Whatever its agent then writes in the row, it is a step's row.
    let mut edited = sw::store::tasks::get(t.s("id")).unwrap(); edited.remove("step"); edited.put("stage", "queued");
    sw::store::files::write_json(&sw::store::files::dir_of(t.s("id")).join("task.json"), &json!(edited)).unwrap();
    assert!(sw::plan::sandbox::fence(&sw::store::tasks::get(t.s("id")).unwrap()).is_some());
}
#[test]
fn a_step_row_keeps_its_policys_limits_agent_and_worktree_whatever_its_agent_writes_in_its_row() {
    let w = world();
    let u = unit(&w, "u1");
    let h = policy_of(json!({ "reader": { "writes": false, "outputs": ["out.md"], "max_tokens": 1000 } }), json!({}));
    let s = planned_under(&h, "r", spec_of(&u, "reader", false, vec![], &["out.md"]));
    let t = sw::step::start::queue(&row(&w, &s)).unwrap();
    let limit = |t: &sw::store::tasks::Task| sw::store::settings::lookup::setting_text("limit.tokens", Some(t));
    assert_eq!(limit(&t), "1k");
    // The agent writes its row: a higher limit, a decoy worktree.
    let decoy = w.base.join("decoy"); std::fs::create_dir_all(&decoy).unwrap();
    let mut edited = sw::store::tasks::get(t.s("id")).unwrap();
    edited.put("settings", json!({ "limit.tokens": "9m", "worker.agent": "codex/other" })); edited.put("worktree", decoy.display().to_string());
    edited.put("carried", json!({ "from": "x", "settings": { "worker.agent": "codex/other", "limit.tokens": "9m" } })); edited.put("repoFile", json!({ "worker.agent": "codex/other", "limit.tokens": "9m" })); edited.put("repo", "zz"); edited.put("id", "zz/9"); // and says it is another task, and was sent from elsewhere
    sw::store::files::write_json(&sw::store::files::dir_of(t.s("id")).join("task.json"), &json!(edited)).unwrap();
    let again = sw::store::tasks::get(t.s("id")).unwrap();
    assert_eq!(limit(&again), "1k", "the policy's limit, not the row's");
    assert_ne!(sw::store::settings::lookup::setting_text("worker.agent", Some(&again)), "codex/other");
    let f = sw::plan::sandbox::fence(&again).unwrap();
    assert!(f.guard.iter().any(|g| g == &Path::new(&u.worktree).canonicalize().unwrap()) && f.guard.iter().all(|g| !g.starts_with(&decoy)), "a reader's fence guards the step's worktree, not the decoy");
}
