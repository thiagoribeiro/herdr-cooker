//! [real programs] A decision reaches a coordinator that is a program: the new binary, a real herdr server of its own
//! (its own sockets, home and panes, none of the person's) and a stand-in for the coordinator's program, with no model
//! behind it, that writes down every line the board types into its terminal. A decision under a mandate arrives in it
//! once, and after the mandate is revoked nothing more does.
use super::*;
use std::process::{Child, Command, Stdio};

struct Herdr { child: Child, env: Vec<(String, String)>, bin: String, sock: String }
impl Drop for Herdr {
    fn drop(&mut self) {
        let _ = Command::new(&self.bin).args(["server", "stop"]).envs(self.env.clone()).stdout(Stdio::null()).stderr(Stdio::null()).status();
        let _ = self.child.kill(); let _ = self.child.wait();
        // the detached pumps the board started for this server end with it
        let _ = Command::new("pkill").args(["-f", &format!("herdr-cooker run coordinator {}", self.sock)]).status();
    }
}
fn wait_for(what: &str, secs: u64, f: impl Fn() -> bool) { for _ in 0..secs * 5 { if f() { return; } std::thread::sleep(std::time::Duration::from_millis(200)); } panic!("{what} did not happen within {secs}s"); }

#[test]
fn real_programs_a_decision_arrives_in_the_coordinators_terminal_once_and_after_a_revoke_nothing_more() {
    let herdr = sw::herdr::cli::bin();
    if Command::new(&herdr).arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| !s.success()).unwrap_or(true) { eprintln!("skipped: no herdr program here"); return; }
    let w = world_with(Opts { repo: true, settings: json!({ "coordinator.agent": "claude", "review.when": "never" }), ..Default::default() });
    let (home, sock, log) = (w.base.join("home"), w.base.join("h.sock").display().to_string(), w.base.join("stub.log"));
    let bin = w.base.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(home.join(".zshrc"), "").unwrap();
    // the coordinator's program: it answers --version, draws a prompt, and writes down each line typed to it
    let stub = bin.join("claude");
    std::fs::write(&stub, "#!/bin/sh\necho \"START $*\" >> \"$STUB_LOG\"\nif [ \"$1\" = \"--version\" ]; then echo \"2.0.0 (Claude Code)\"; exit 0; fi\nprintf '\\n  stand-in ready\\n\\n> '\nwhile IFS= read -r line; do\n  printf 'PROMPT %s\\n' \"$line\" >> \"$STUB_LOG\"\n  case \"$line\" in \"Board decision:\"*) printf '\\n* Thinking... (esc to interrupt)\\n'; sleep 2; printf '\\ndone\\n\\n> ';; esac\ndone\n").unwrap();
    { use std::os::unix::fs::PermissionsExt; std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap(); }
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
    let env: Vec<(String, String)> = [("HERDR_SOCKET_PATH", sock.as_str()), ("HERDR_CONFIG_PATH", &home.join(".config/herdr/config.toml").display().to_string()), ("HERDR_BIN_PATH", herdr.as_str()), ("PATH", path.as_str()), ("STUB_LOG", &log.display().to_string()), ("HOME", &home.display().to_string())]
        .iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let clean = |c: &mut Command| { for k in ["HERDR_ENV", "HERDR_PANE_ID", "HERDR_TAB_ID", "HERDR_WORKSPACE_ID", "HERDR_PLUGIN_ID", "HERDR_COOKER_INLINE", "HERDR_COOKER_ID"] { c.env_remove(k); } c.envs(env.clone()); };
    let mut server = Command::new(&herdr); server.arg("server").stdout(Stdio::null()).stderr(Stdio::null()); clean(&mut server);
    let _server = Herdr { child: server.spawn().unwrap(), env: env.clone(), bin: herdr.clone(), sock: sock.clone() };
    wait_for("herdr's server", 20, || std::os::unix::net::UnixStream::connect(&sock).is_ok());
    let run = |args: &[&str]| -> String {
        let mut c = Command::new(env!("CARGO_BIN_EXE_herdr-cooker")); c.args(args).current_dir(&w.root); clean(&mut c);
        let o = c.output().unwrap();
        assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).into_owned()
    };
    let (co, prompts) = (Co::project(&sock, "proj"), || read(&log).lines().filter(|l| l.starts_with("PROMPT Board decision:")).count());
    assert!(run(&["mandate", "add", "--project", "proj", "--tasks", "proj/1-3", "--rights", "approve_plan,correct"]).contains("m1"));
    let first = w.add("Plan one");
    plan_ready(&first, "The plan.");
    // the keeper's pass: the decision goes in the Coordinator's queue, the pump starts the program and types it in
    run(&["housekeep"]);
    wait_for("the decision in the coordinator's terminal", 90, || prompts() == 1);
    wait_for("the rest of its message", 20, || read(&log).contains("</herdr-cooker-decision>"));
    let typed = read(&log);
    assert!(typed.contains(&format!("\"task\":\"{first}\"")) && typed.contains("\"kind\":\"plan\"") && typed.contains("approve_plan"), "{typed}");
    wait_for("the ledger to say delivered", 20, || { run(&["housekeep"]); sw::coordinator::decide_queue::of(&co).iter().any(|i| i.s("state") == "delivered") });
    assert!(!sw::autopilot::record::is_on(&co), "autopilot never came on");
    // revoked: the next plan that waits sends nothing, and the first is not asked again
    run(&["mandate", "revoke", "m1"]);
    let second = w.add("Plan two");
    plan_ready(&second, "Another plan.");
    for _ in 0..4 { run(&["housekeep"]); std::thread::sleep(std::time::Duration::from_millis(600)); }
    assert_eq!(prompts(), 1, "{}", read(&log));
    assert!(sw::coordinator::decide_queue::of(&co).iter().all(|i| i.s("task") != second), "{:?}", sw::coordinator::decide_queue::of(&co));
    assert!(sw::coordinator::state::get(&co).unwrap().arr("queue").is_empty());
}
