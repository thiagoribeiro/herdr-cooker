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

/// A policy authorized: from now on the mount holds for every agent the board starts.
fn policy(_: &[&str]) -> String { authorized(json!({ "schema_version": 1, "roles": { "plain": { "writes": true, "outputs": ["out.md"] } } })) }
#[test]
fn real_programs_an_agent_in_the_mount_cannot_clear_the_budget_ledger_nor_ask_the_users_session_to_run_something_outside_it() {
    let w = world();
    if let Some(why) = Tool::Bwrap.why_not(&w.base) { eprintln!("skipped: {why}"); return; }
    let _e = scoped_env(&w, &[("HERDR_COOKER_SANDBOX", "bwrap")]);
    policy(&[]);
    let ledger = sw::store::files::data_dir().join("budget-ledger.json");
    std::fs::write(&ledger, "{\"owners\":{}}").unwrap();
    let f = sw::plan::sandbox::fence(&task(&w.add("By hand"))).unwrap();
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
fn an_agent_started_in_the_mount_is_named_to_herdr_so_that_the_board_finds_it_and_herdrs_control_sockets_are_not_in_its_mount() {
    let w = world();
    let cfg = w.base.join("cfg"); std::fs::create_dir_all(cfg.join("herdr")).unwrap();
    let _e = scoped_env(&w, &[("HERDR_COOKER_SANDBOX", "bwrap"), ("XDG_CONFIG_HOME", &cfg.display().to_string()), ("HERDR_SOCKET_PATH", &w.base.join("elsewhere.sock").display().to_string())]);
    policy(&[]);
    let t = w.add("By hand");
    delegate(&t); settle(&t);
    // `pane run` makes the agent; herdr names it only when it is told to: the row's own name is what the board looks for.
    let id = task(&t).s("id").to_string();
    assert!(calls(&w).iter().any(|c| c.starts_with("agent rename ") && c.ends_with(&format!("sw-{}", id.replace('/', "-")))), "{:?}", calls(&w));
    let f = sw::plan::sandbox::fence(&task(&t)).unwrap();
    assert!(f.blank.iter().any(|b| b.ends_with("cfg/herdr")), "herdr's folder: its sockets, and those of the sessions made later, are out of reach: {:?}", f.blank);
    assert!(f.hide.iter().any(|h| h.ends_with("elsewhere.sock")) || !w.base.join("elsewhere.sock").exists(), "a socket the program was told of, where it is: {:?}", f.hide);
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
    let _e = scoped_env(&w, &[("HERDR_COOKER_SANDBOX", "bwrap"), ("XDG_CONFIG_HOME", &cfg.display().to_string()), ("HERDR_SOCKET_PATH", &paths[2].display().to_string())]);
    policy(&[]);
    let f = sw::plan::sandbox::fence(&task(&w.add("By hand"))).unwrap();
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
fn a_ledger_that_did_not_exist_is_held_empty_for_the_mount_and_the_board_still_writes_it_whole_afterwards() {
    let w = world_with(Opts { repo: true, settings: json!({ "budget.tokens": "1k" }), ..Default::default() });
    let file = sw::store::files::data_dir().join("budget-ledger.json");
    assert!(!file.exists() && !sw::budget::exists());
    let _e = scoped_env(&w, &[("HERDR_COOKER_SANDBOX", "bwrap")]);
    policy(&[]);
    let f = sw::plan::sandbox::fence(&task(&w.add("By hand"))).unwrap();
    assert!(file.exists() && f.guard.iter().any(|g| g.ends_with("budget-ledger.json")), "a file is there to hold read-only before anything is written: {:?}", f.guard);
    assert!(!sw::budget::exists(), "an empty file is no ledger: nothing is tracked by it");
    sw::budget::acquire("task:a", "r", "agent", Some(0)).unwrap();
    assert!(sw::budget::exists() && std::fs::read_to_string(&file).unwrap().contains("task:a"), "the board writes it whole, as before");
    assert!(sw::budget::status().unwrap()["owners"]["task:a"].is_object());
}
