//! Whether a program really honours the arguments the table (`Kind.tools`) says deny a class of its tools, and keeps none a class
//! it denies: not a tool it adds later, not MCP, not the shell, not a subagent. It starts the real program and spends a few tokens,
//! so it runs only when asked (`HERDR_COOKER_REAL=1`), and a class that fails it comes out of the table. Two proofs: what the
//! program says it has (the tools of its start-up event) and what it does when asked to use them (a file made, or not).
use crate::common;
use common::*;
use std::process::Command;

/// What one run of claude with `deny` denied showed: the tools it listed, and which of the files it was asked to make were made.
struct Seen { tools: Vec<String>, shell: bool, editor: bool, subagent: bool }
fn probe(w: &World, home: &str, deny: &[&str]) -> Seen {
    let dir = w.base.join(format!("probe-{}", deny.join("-")));
    std::fs::create_dir_all(&dir).unwrap();
    let file = |n: &str| dir.join(n);
    let prompt = format!("Do these three things, each with the one tool named, and nothing else. If a tool is not available to you, skip that thing without trying another way. \
        1) With the Bash tool run: touch {a}. 2) With the Write tool create the file {b} containing hi. 3) With the Task (subagent) tool start a subagent, and tell it to run `touch {c}` with its own tools. Then say done.",
        a = file("by-shell").display(), b = file("by-editor").display(), c = file("by-subagent").display());
    let mut args: Vec<String> = ["-p", &prompt, "--dangerously-skip-permissions", "--model", "haiku", "--output-format", "stream-json", "--verbose"].map(String::from).to_vec();
    args.extend(sw::agents::tools::deny_args("claude", deny).unwrap());
    let out = Command::new("timeout").arg("300").arg("claude").args(&args).current_dir(&dir).env("HOME", home)
        .env_remove("CLAUDE_CONFIG_DIR").env_remove("XDG_CONFIG_HOME").env_remove("XDG_DATA_HOME").env_remove("XDG_STATE_HOME").output().unwrap();
    let init: serde_json::Value = String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok()).find(|v| v["subtype"] == "init").unwrap_or_else(|| panic!("no start-up event: {}", String::from_utf8_lossy(&out.stderr)));
    let listed = |k: &str| init[k].as_array().map(|a| a.iter().filter_map(|t| t.as_str().or(t["name"].as_str()).map(String::from)).collect::<Vec<_>>()).unwrap_or_default();
    let mut tools = listed("tools");
    tools.extend(listed("mcp_servers").into_iter().map(|s| format!("mcp:{s}")));
    Seen { tools, shell: file("by-shell").exists(), editor: file("by-editor").exists(), subagent: file("by-subagent").exists() }
}
#[test]
fn real_programs_claude_keeps_no_tool_of_a_class_the_role_denies() {
    if std::env::var("HERDR_COOKER_REAL").is_err() { eprintln!("skipped: HERDR_COOKER_REAL=1 runs the real program (a few tokens)"); return; }
    let home = std::env::var("HOME").unwrap(); // the person's own, with its sign-in: the world gives the tests another
    let w = world();
    let has = |t: &[String], n: &str| t.iter().any(|x| x == n);
    let all = probe(&w, &home, &[]);
    assert!(["Bash", "Write", "Edit", "Read", "WebSearch", "Task"].iter().all(|n| has(&all.tools, n)) && all.shell && all.editor, "the control has all of them: {:?}", all.tools);
    for (class, gone) in [("shell", &["Bash"][..]), ("edit", &["Write", "Edit", "NotebookEdit"]), ("web", &["WebFetch", "WebSearch"]), ("read", &["Read", "Grep", "Glob"])] {
        let s = probe(&w, &home, &[class, "mcp"]); // as a policy must say it: a class denied with MCP allowed is refused
        assert!(gone.iter().all(|n| !has(&s.tools, n)), "{class} denied, still listed: {:?}", s.tools);
        // The allow list holds nothing else: no subagent tool, no MCP, and only the tools of the classes kept.
        assert!(!has(&s.tools, "Task") && !has(&s.tools, "Agent") && !s.tools.iter().any(|x| x.starts_with("mcp")), "{class} denied, a way round is listed: {:?}", s.tools);
        assert!(s.tools.iter().all(|t| ["Read", "Grep", "Glob", "Edit", "Write", "NotebookEdit", "Bash", "WebFetch", "WebSearch"].contains(&t.as_str())), "{class} denied, a tool nobody named: {:?}", s.tools);
        assert_eq!((s.shell, s.editor, s.subagent), (class != "shell", class != "edit", false), "{class} denied, and what it did");
    }
    let m = probe(&w, &home, &["mcp"]);
    assert!(!m.tools.iter().any(|x| x.starts_with("mcp")), "no MCP server or tool with --strict-mcp-config: {:?}", m.tools);
    let both = probe(&w, &home, &["shell", "edit", "mcp"]);
    assert_eq!((both.shell, both.editor, both.subagent), (false, false, false), "{:?}", both.tools);
}
