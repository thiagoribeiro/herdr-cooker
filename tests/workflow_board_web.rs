//! The workflows screen on the web board: the page shows the same runs in the terminal's words, every button asks first and is the board's own
//! key, a device that only watches cannot act, a run starts from the empty list, and the page's script draws what the board sends.
use crate::common;
use crate::workflow_board::{at_human, exists};
use common::workflow::*;
use serde_json::json;
use sw::json::*;

const PAGE: &str = include_str!("../crates/web/src/webui/page/flows.js");
const BOARD_JS: &str = include_str!("../crates/web/src/webui/page/board.js");

#[test]
fn the_web_board_shows_the_same_run_with_the_terminals_words_asks_before_acting_and_refuses_a_watcher() {
    let f = started(json!({}));
    at_human(&f);
    let snap = common::board::web(&f.w, "press", json!({ "id": "workflows" }));
    let words = |v: &serde_json::Value| v.arr("rows").iter().map(|r| r.arr("line").iter().map(|p| p.s("t")).collect::<String>()).collect::<Vec<_>>().join("\n");
    let rows = words(&snap.at("flows"));
    assert!(rows.contains("＋ start") && rows.contains("r1") && rows.contains("waiting human"), "{rows}");
    let snap = common::board::web(&f.w, "flowpick", json!({ "run": "r1", "step": "" }));
    assert!(snap.at("flows").arr("rows").iter().any(|r| r.b("on") && r.s("run") == "r1"));
    assert!(snap.arr("actions").iter().any(|a| a.s("id") == "yes"), "{}", snap.at("actions"));
    // a button asks first; nothing is done until the answer
    let asked = common::board::web(&f.w, "press", json!({ "id": "yes" }));
    assert!(asked.at("ask").t("q").contains("Approve r1") && !exists("r1", "approval-0.json"));
    // a device that only watches can look and cannot answer
    assert!(common::board::web_as(&f.w, "test", "send", json!({ "text": "yes", "role": "watch" })).unwrap_err().contains("can only watch"));
    assert!(common::board::web_as(&f.w, "test", "press", json!({ "id": "sayYes", "role": "watch" })).unwrap_err().contains("can only watch"));
    assert!(!exists("r1", "approval-0.json"));
    common::board::web(&f.w, "press", json!({ "id": "sayYes" }));
    assert!(exists("r1", "approval-0.json"));
}
#[test]
fn the_web_board_starts_a_run_from_an_empty_list_the_way_the_terminal_does() {
    let w = common::world();
    catalog(DAG);
    let eng = FakeEngine::new();
    sw::workflow::dagu::set_fake(Some(eng.clone()));
    policy(json!({}));
    let snap = common::board::web(&w, "press", json!({ "id": "workflows" }));
    let st = snap.at("flows").at("start");
    assert_eq!((st.arr("workflows").len(), st.arr("policies").len()), (1, 1), "{st}");
    assert!(!snap.at("flows").at("empty").is_null());
    let kept = common::board::web(&w, "send", json!({ "text": "Add a greeting." }));
    assert!(kept.at("ask").t("q").contains("Start tdd as tdd-1?"), "{}", kept.at("ask"));
    assert_eq!(eng.count("enqueue"), 0);
    let done = common::board::web(&w, "press", json!({ "id": "sayYes" }));
    assert_eq!(eng.count("enqueue:tdd-1"), 1);
    assert!(done.at("flows").arr("rows").iter().any(|r| r.s("run") == "tdd-1"), "{}", done.at("flows"));
}
#[test]
fn the_page_draws_what_the_board_sends_and_every_button_is_the_boards_own_key() {
    for part in ["f.rows.map", "ink(r.line)", "f.detail.flatMap", "snap.actions", "onPress(b.id)", "onTap(r.run, r.step)", "onSend(text)", "f.start"] { assert!(PAGE.contains(part), "{part}"); }
    assert!(BOARD_JS.contains(r#"call("flowpick""#) && BOARD_JS.contains(r#"press("back")"#) && BOARD_JS.contains(r#"classList.toggle("has-flows""#));
}
