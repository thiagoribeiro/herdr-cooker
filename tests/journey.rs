//! Whole journeys that work today, kept as the baseline later phases must not break (docs/capability-matrix.md): a
//! Claude task from its plan to its merge as one card, and words typed straight into the agent's own box, which the
//! brief carries on and the journal records (who and when, never the words).
use crate::common;
use common::*;
use serde_json::json;
use sw::journal;
use sw::json::*;

fn stage_and_group(id: &str) -> (String, String) { (task(id).t("stage"), sw::shown::states::group_of(&sw::shown::states::as_row(&row(id))).to_string()) }

#[test]
fn a_claude_task_goes_from_its_plan_to_its_merge_as_one_card_and_the_journal_says_each_step() {
    let w = world_with(Opts { repo: true, settings: json!({ "plan.approve": "you" }), repo_settings: Some(json!({ "check.command": "test -f f.txt" })), ..Default::default() });
    unsafe { std::env::set_var("HERDR_COOKER_SANDBOX", "bwrap") };
    w.patch(|s| s["pids"] = json!(true));
    w.script(json!({ "worker": [{ "plan": "# Plan\n\n1. Add f.txt.\n", "note": "Planned." }, { "files": { "f.txt": "v1\n" }, "commit": "v1", "note": "Added f.txt." }],
        "reviewer": [{ "verdict": { "meets": true, "text": "Works.", "findings": [] } }] }));
    let id = w.add("Add f");
    assert_eq!(stage_and_group(&id).0, "todo");
    delegate(&id);
    // The plan waits for your yes, under "needs you", with nothing built.
    let t = settle(&id);
    assert_eq!((t.s("stage"), t.s("agent")), ("plan", "claude"), "{}", t.at("failure"));
    assert_eq!(stage_and_group(&id).1, "needs you");
    assert!(!std::path::Path::new(t.s("worktree")).join("f.txt").exists());
    let (pane, tree) = (t.at("link").t("pane"), t.t("worktree"));
    // The yes builds it; the check and the review run; the merge waits for its own yes.
    sw::actions::plan::approve_plan(&id).unwrap();
    let t = settle(&id);
    assert_eq!(t.s("stage"), "approval", "{}", t.at("failure"));
    assert_eq!((t.at("review").at("pass"), stage_and_group(&id).1.as_str()), (&json!(true), "ready to approve"));
    assert!(t.at("plan").b("built") && t.at("checkPassed").b("head"));
    sw::actions::finish_line::approve(&id, None, false).unwrap();
    let t = settle(&id);
    assert_eq!(t.s("stage"), "done", "{}", t.at("failure"));
    assert_eq!(read(&w.root.join("f.txt")), "v1\n");
    // One card all the way: the same id, the same worktree and pane until the merge cleaned them up.
    assert_eq!((t.t("id"), t.at("link").t("pane"), t.t("worktree")), (id.clone(), pane, tree));
    // The journal: each step once, in order, with no model asked for any of it.
    let e = journal_kinds(&id);
    let first = |k: &str| e.iter().position(|x| x == k).unwrap_or_else(|| panic!("{k} in {e:?}"));
    let order = ["task.created", "task.delegated", "agent.started", "check.completed", "review.completed", "human.approved", "task.merged"].map(first);
    assert!(order.windows(2).all(|p| p[0] < p[1]), "{e:?}");
    assert!(!e.iter().any(|x| x.starts_with("watcher.")), "{e:?}");
}

#[test]
fn words_typed_straight_into_the_agents_box_show_in_its_chat_reach_the_brief_and_the_journal_says_who_and_when() {
    let w = world_with(Opts { repo: true, settings: json!({ "review.when": "never" }), ..Default::default() });
    w.script(json!({ "worker": [{ "status": "working" }] }));
    let id = w.add("Format v2");
    delegate(&id);
    let t = settle(&id);
    let board_said = prompts(&w, t.at("link").s("pane"))[0].clone();
    // Its conversation as Claude Code saves it: the board's prompt, its answer, then a turn you typed in the agent's
    // own pane (the board never typed it, so nothing noted it), a tool, and the end of that turn with its tokens.
    sw::clock::set(Some(2_000_000_000_000));
    let at = |s: i64| sw::clock::iso(2_000_000_000_000 + s * 1000);
    let said = |s: i64, mid: &str, content: serde_json::Value, stop: &str| json!({ "type": "assistant", "timestamp": at(s), "message": { "id": mid, "role": "assistant", "model": "claude-opus-5-5", "content": content, "stop_reason": stop, "usage": { "input_tokens": 100, "output_tokens": 20 } } });
    let typed = "Use the v3 format instead.";
    let rows = [json!({ "type": "user", "timestamp": at(0), "message": { "role": "user", "content": board_said } }),
        said(1, "m0", json!([{ "type": "text", "text": "On it." }]), "end_turn"),
        json!({ "type": "user", "timestamp": at(5), "message": { "role": "user", "content": typed } }),
        said(6, "m1", json!([{ "type": "tool_use", "id": "t1", "name": "Bash", "input": { "command": "npm test" } }]), "tool_use"),
        json!({ "type": "user", "timestamp": at(7), "message": { "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "t1", "content": "ok" }] } }),
        said(8, "m2", json!([{ "type": "text", "text": "Switched to v3." }]), "end_turn")];
    let file = jsonl(&claude_log(t.s("session")), &rows);
    // What the board reads of the turn: its end, its last words, its tokens and when your words started it.
    let turn = sw::agents::read_turn::read_turn("claude", &file, sw::agents::read_turn::TAIL).unwrap();
    assert_eq!((turn.finished, turn.said.as_str(), turn.began), (true, "Switched to v3.", sw::clock::now() + 5000));
    assert!(turn.usage.is_some());
    // The task's chat shows your words, under your name.
    let mut b = common::board::open(&w.root, 34);
    b.s.sel = id.clone(); b.load();
    let parts = sw::board::view::talk::talk(b.s.current().unwrap()).parts;
    assert!(parts.iter().any(|p| p.sent && p.by == "You" && p.text == typed), "{:?}", parts.iter().map(|p| (&p.by, &p.text)).collect::<Vec<_>>());
    // The turn ends and the board handles it (its journal says so). The brief a next agent gets (fallback, a restart
    // that cannot resume) carries your words; the journal says once that you stepped in, and when, without them.
    let pane = t.at("link").t("pane");
    pane_status(&w, &pane, "done", true);
    settle(&id);
    assert!(journal_kinds(&id).iter().any(|k| k == "agent.turn_ended"), "{:?}", journal_kinds(&id));
    assert!(sw::delegate::brief::brief(&task(&id), "").contains(typed));
    assert_eq!(sw::store::said_by::people(&id), [("you".to_string(), typed.to_string(), sw::clock::now() + 5000)]);
    let stepped: Vec<_> = journal::read().0.into_iter().filter(|e| e.s("taskId") == id && e.s("eventType") == "human.intervened").collect();
    assert_eq!(stepped.iter().map(|e| (e.t("by"), e.i("at"))).collect::<Vec<_>>(), [("you".to_string(), sw::clock::now() + 5000)]);
    assert!(!journal::read().0.iter().any(|e| e.to_string().contains(typed)));
}
