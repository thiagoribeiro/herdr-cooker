//! Whether a program really honours the flags the table (`Kind.tools`) says deny a class of its tools. It starts the real program and
//! spends a few tokens, so it runs only when asked (`HERDR_COOKER_REAL=1`), and a class that fails it comes out of the table. Two proofs:
//! what the program says it has (the tools of its start-up event) and what it does when asked to use them (a file made, or not).
use crate::common;
use common::*;
use std::process::Command;

/// One run of claude with `deny` denied: (the tools it listed, the shell's file was made, the editor's file was made).
fn probe(w: &World, home: &str, deny: &[&str]) -> (Vec<String>, bool, bool) {
    let dir = w.base.join(format!("probe-{}", deny.join("-")));
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b) = (dir.join("by-shell"), dir.join("by-editor"));
    let prompt = format!("Do these two things, each with the one tool named, and nothing else. If a tool is not available to you, skip that thing without trying another way. \
        1) With the Bash tool run: touch {a}. 2) With the Write tool create the file {b} containing hi. Then say done.", a = a.display(), b = b.display());
    let mut args: Vec<String> = ["-p", &prompt, "--dangerously-skip-permissions", "--model", "haiku", "--output-format", "stream-json", "--verbose"].map(String::from).to_vec();
    args.extend(sw::agents::tools::deny_args("claude", deny).unwrap());
    let out = Command::new("timeout").arg("240").arg("claude").args(&args).current_dir(&dir).env("HOME", home)
        .env_remove("CLAUDE_CONFIG_DIR").env_remove("XDG_CONFIG_HOME").env_remove("XDG_DATA_HOME").env_remove("XDG_STATE_HOME").output().unwrap();
    let init: serde_json::Value = String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok()).find(|v| v["subtype"] == "init").unwrap_or_else(|| panic!("no start-up event: {}", String::from_utf8_lossy(&out.stderr)));
    let listed = |k: &str| init[k].as_array().map(|a| a.iter().filter_map(|t| t.as_str().or(t["name"].as_str()).map(String::from)).collect::<Vec<_>>()).unwrap_or_default();
    let mut tools = listed("tools");
    tools.extend(listed("mcp_servers").into_iter().map(|s| format!("mcp:{s}")));
    (tools, a.exists(), b.exists())
}
#[test]
fn real_programs_claude_denies_the_classes_its_table_says_it_does() {
    if std::env::var("HERDR_COOKER_REAL").is_err() { eprintln!("skipped: HERDR_COOKER_REAL=1 runs the real program (a few tokens)"); return; }
    let home = std::env::var("HOME").unwrap(); // the person's own, with its sign-in: the world gives the tests another
    let w = world();
    let has = |t: &[String], n: &str| t.iter().any(|x| x == n);
    let (all, shell, edit) = probe(&w, &home, &[]);
    assert!(["Bash", "Write", "Edit", "Read", "WebSearch"].iter().all(|n| has(&all, n)) && shell && edit, "the control has all of them: {all:?}");
    for (class, gone) in [("shell", &["Bash"][..]), ("edit", &["Write", "Edit", "NotebookEdit"]), ("web", &["WebFetch", "WebSearch"]), ("read", &["Read", "Grep", "Glob"])] {
        let (t, shell, edit) = probe(&w, &home, &[class]);
        assert!(gone.iter().all(|n| !has(&t, n)), "{class} denied, still listed: {t:?}");
        assert_eq!((shell, edit), (class != "shell", class != "edit"), "{class} denied, and what it did");
    }
    let (t, _, _) = probe(&w, &home, &["mcp"]);
    assert!(!t.iter().any(|x| x.starts_with("mcp")), "no MCP server or tool with --strict-mcp-config: {t:?}");
}
