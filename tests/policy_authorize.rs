//! A policy counts only when the human authorized it, by its hash: a request that brings other models, bigger limits or a retry is another
//! hash and is refused; no agent can authorize one; what a policy sets for a row never passes what the human set.
use crate::common;
use common::exec::{authorize, refs_with, POLICY};
use common::step::*;
use common::*;
use serde_json::{json, Value};
use sw::exec::policy::{self, Policy};
use sw::step::request::{begin, Request};

fn request(hash: &str, run: &str, u: &sw::exec::record::Unit) -> Request {
    Request { run_id: run.into(), step_id: "plan".into(), iteration: 0, refs: refs_with(hash), spec: spec(u, &["plan.md"]), prompt: "Do it.".into() }
}
fn base() -> Value { serde_json::from_str(POLICY).unwrap() }
fn with(path: &[&str], v: Value) -> String { let mut p = base(); let mut at = &mut p; for k in &path[..path.len() - 1] { at = &mut at[*k]; } at[path[path.len() - 1]] = v; p.to_string() }

#[test]
fn a_request_names_only_a_policy_the_human_authorized_and_another_one_is_another_hash() {
    let w = world();
    let u = unit(&w, "u1");
    let good = authorize(POLICY);
    begin(&request(&good, "r1", &u)).unwrap();
    // Other models, a bigger limit, a retry or a fallback, a new role: each is another hash, which nobody authorized.
    for text in [with(&["max_retries"], json!(9)), with(&["max_tokens"], json!(100_000_000)), with(&["roles", "implementer", "agents"], json!(["codex/gpt-6.1-sol", "claude/opus"])), with(&["roles", "implementer", "max_tokens"], json!(9_000_000_000u64)), with(&["max_rounds"], json!(50))] {
        let h = Policy::parse(&text).unwrap().hash();
        assert_ne!(h, good);
        let e = begin(&request(&h, "r2", &u)).unwrap_err().msg;
        assert!(e.contains("not authorized"), "{e}");
        assert!(sw::exec::record::run("r2").unwrap().is_none(), "nothing was made for a policy nobody authorized");
    }
    // The run keeps its policy for life: another authorized one under the same run is refused.
    let other = authorize(&with(&["max_retries"], json!(3)));
    assert!(begin(&request(&other, "r1", &u)).unwrap_err().msg.contains("already exists with other references"));
    // The step must fit its role: writes, input and output names.
    let mut q = request(&good, "r3", &u);
    q.spec.outputs = vec!["other.md".into()];
    assert!(begin(&q).unwrap_err().msg.contains("makes no output"));
    q.spec.outputs = vec![]; q.spec.writes = false;
    assert!(begin(&q).unwrap_err().msg.contains("does not write") || begin(&q).unwrap_err().msg.contains("writes"));
}
#[test]
fn a_policy_that_cannot_be_enforced_or_that_reaches_beyond_a_role_is_refused_when_read() {
    for bad in [
        r#"{"schema_version":1,"roles":{"a":{"writes":true}},"push":true}"#,                                  // no push, merge or deploy field exists
        r#"{"schema_version":1,"roles":{"a":{"writes":true,"merge":true}}}"#,
        r#"{"schema_version":2,"roles":{"a":{"writes":true}}}"#,
        r#"{"schema_version":1,"roles":{}}"#,
        r#"{"schema_version":1,"roles":{"a":{"writes":false,"tools":{"shell":true,"web":false}}}}"#,          // a cut network would cut the agent's API too
        r#"{"schema_version":1,"roles":{"a":{"writes":false,"tools":{"read":false,"mcp":false}}}}"#,          // the shell reads every file
        r#"{"schema_version":1,"roles":{"a":{"writes":false,"tools":{"web":false}}}}"#,                       // an MCP server brings tools of every class
        r#"{"schema_version":1,"roles":{"a":{"writes":true,"tools":{"edit":false}}}}"#,
        r#"{"schema_version":1,"roles":{"a":{"writes":true,"agents":[" "]}}}"#,
        r#"{"schema_version":1,"roles":{"a/b":{"writes":true}}}"#,
        r#"{"schema_version":1,"roles":{"a":{"writes":true}},"protected":["../x"]}"#,
        r#"{"schema_version":1,"roles":{"a":{"writes":true}},"protected":["/etc"]}"#,
        r#"{"schema_version":1,"roles":{"a":{"writes":true}},"protected_base":true}"#,                        // a base to hold nothing to
    ] { assert!(Policy::parse(bad).is_err(), "{bad}"); }
    // What is kept is what its name says: a file changed by hand is not used.
    let w = world();
    let h = authorize(POLICY);
    let f = sw::store::files::data_dir().join("policy").join(format!("{}.json", h.strip_prefix("sha256:").unwrap()));
    let mut o: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
    o["policy"]["max_tokens"] = json!(1);
    std::fs::write(&f, o.to_string()).unwrap();
    assert!(policy::get(&h).unwrap_err().msg.contains("does not hold what its name says"));
    drop(w);
}
#[test]
fn the_human_authorizes_and_revokes_through_the_command_and_no_agent_can() {
    let w = world();
    let u = unit(&w, "u1");
    let file = w.base.join("policy.json");
    std::fs::write(&file, with(&["roles", "implementer", "agents"], json!(["claude/opus"]))).unwrap();
    let said = common::pilot::ok(&["policy", "authorize", &file.display().to_string()]);
    let hash = said.lines().next().unwrap().trim_start_matches("Authorized: ").to_string();
    assert!(common::pilot::ok(&["policy", "list"]).contains(&hash));
    // A program the catalog does not know is refused with the rest of the file.
    std::fs::write(&file, with(&["roles", "implementer", "agents"], json!(["nonesuch/model-x"]))).unwrap();
    assert!(common::pilot::cli(&["policy", "authorize", &file.display().to_string()]).is_err());
    // An agent of a task, or an autopilot turn, never runs the writing ones; it may read.
    let task = sw::json::obj(json!({ "id": "proj/1" }));
    for sub in ["authorize", "revoke"] { assert!(sw::autopilot::allow::guard("policy", &["policy".into(), sub.into()], &sw::json::Obj::new(), Some((&task, "agent"))).is_err(), "{sub}"); }
    assert!(sw::autopilot::allow::guard("policy", &["policy".into(), "list".into()], &sw::json::Obj::new(), Some((&task, "agent"))).is_ok());
    // Revoked: the step that exists is still followed, a new one is not made, nothing new launches.
    let s = begin(&request(&hash, "r1", &u)).unwrap();
    common::pilot::ok(&["policy", "revoke", &hash]);
    assert_eq!(begin(&request(&hash, "r1", &u)).unwrap(), s, "what exists is found again");
    assert!(begin(&request(&hash, "r2", &u)).unwrap_err().msg.contains("revoked"));
    assert!(sw::step::start::start(&w.root, &s, "go").unwrap_err().msg.contains("revoked"));
    assert!(sw::exec::record::must(&s).unwrap().claim.is_none(), "refused before the claim: nothing was started");
}
#[test]
fn what_a_policy_asks_of_a_row_is_lower_than_what_the_human_set_and_a_flag_never_raises_it() {
    let w = world_with(Opts { repo: true, settings: json!({ "limit.tokens": "100k", "limit.time": "30m" }), ..Default::default() });
    let u = unit(&w, "u1");
    let name = repo_name(&w);
    let n = std::cell::Cell::new(0);
    let setting = |hash: &str, key: &str| -> Option<String> {
        n.set(n.get() + 1);
        let s = planned_in(&format!("run{}", n.get()), hash, "plan", spec(&u, &[]));
        sw::policy::launch::settings(&name, &s).unwrap().into_iter().find(|(k, _)| k == key).map(|(_, v)| sw::json::text(&v))
    };
    let role = |extra: Value| { let mut p = base(); for (k, v) in extra.as_object().unwrap() { p["roles"]["implementer"][k] = v.clone(); } authorized(p) };
    assert_eq!(setting(&role(json!({ "max_tokens": 500_000, "timeout_ms": 7_200_000 })), "limit.tokens").as_deref(), Some("100000"), "the human's lower limit stays");
    assert_eq!(setting(&role(json!({ "max_tokens": 500_000, "timeout_ms": 7_200_000 })), "limit.time").as_deref(), Some("1800s"));
    assert_eq!(setting(&role(json!({ "max_tokens": 50_000, "timeout_ms": 60_000 })), "limit.tokens").as_deref(), Some("50000"));
    assert_eq!(setting(&role(json!({ "max_tokens": 50_000, "timeout_ms": 60_000 })), "limit.time").as_deref(), Some("60s"));
    let none = role(json!({ "agents": ["claude/opus", "claude/sonnet"] }));
    assert_eq!(setting(&none, "worker.agent").as_deref(), Some("claude/opus"));
    // Another attempt on the next entry; the last repeats. No model, effort or limit of the human is written.
    let r = sw::exec::policy::get(&none).unwrap().policy.roles["implementer"].clone();
    assert_eq!([1, 2, 3].map(|n| sw::policy::launch::agent_for(&r, n)), [Some("claude/opus"), Some("claude/sonnet"), Some("claude/sonnet")]);
    assert_eq!(sw::store::settings::lookup::setting_text("limit.tokens", None), "100k");
    let at = planned_in("rt", &role(json!({ "timeout_ms": 3_600_000 })), "t", spec(&u, &[])).at();
    assert_eq!(sw::policy::launch::timeout(&at, Some(86_400_000)).unwrap(), Some(3_600_000));
    assert_eq!(sw::policy::launch::timeout(&at, Some(1_000)).unwrap(), Some(1_000));
    assert_eq!(sw::policy::launch::timeout(&at, None).unwrap(), Some(3_600_000));
}
#[test]
fn a_record_an_agent_wrote_or_changed_is_no_authorization_and_nothing_starts_under_it() {
    let w = world();
    let u = unit(&w, "u1");
    let h = authorize(POLICY);
    let folder = sw::exec::policy::dir();
    let f = folder.join(format!("{}.json", h.strip_prefix("sha256:").unwrap()));
    // A valid policy and the matching hash, written straight into the folder as an agent could: it was never authorized.
    let other = policy::Policy::parse(&with(&["max_retries"], json!(5))).unwrap();
    let oh = other.hash();
    let of = folder.join(format!("{}.json", oh.strip_prefix("sha256:").unwrap()));
    let record = |at: i64, revoked: i64, seal: &str| json!({ "policy": serde_json::to_value(&other).unwrap(), "authorized_at": at, "revoked_at": revoked, "seal": seal });
    for forged in [record(1, 0, ""), record(1, 0, "sha256:00"), record(1, 0, &serde_json::from_str::<Value>(&std::fs::read_to_string(&f).unwrap()).unwrap()["seal"].as_str().unwrap().to_string())] {
        std::fs::write(&of, forged.to_string()).unwrap();
        assert!(policy::get(&oh).unwrap_err().msg.contains("not authorized by the human's command"), "{forged}");
        // Nothing starts or is made under it: no run, no step, no launch.
        assert!(begin(&request(&oh, "r1", &u)).unwrap_err().msg.contains("not authorized by the human's command"));
        assert!(sw::exec::record::run("r1").unwrap().is_none());
    }
    // (The third is the seal of another record, copied: a seal fits its own record only.)
    // The record of the human's own, edited: a revoke undone, the dates moved, the policy swapped.
    sw::exec::policy::revoke(&h).unwrap();
    assert!(policy::get(&h).unwrap().revoked);
    let mut o: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
    o["revoked_at"] = json!(0);
    std::fs::write(&f, o.to_string()).unwrap();
    assert!(policy::get(&h).unwrap_err().msg.contains("not authorized by the human's command"), "an undone revoke is no authorization");
    // The human's command writes it again: authorized once more, and sealed.
    assert_eq!(authorize(POLICY), h);
    assert!(!policy::get(&h).unwrap().revoked);
    // The record of a run keeps its policy: a policy that is changed or gone is an error, never another policy.
    std::fs::remove_file(&f).unwrap();
    assert!(policy::get(&h).unwrap_err().msg.contains("is not authorized"));
}
#[test]
fn two_first_authorizations_at_once_both_hold_and_the_key_is_made_once() {
    let w = world();
    let (a, b) = (with(&["max_retries"], json!(1)), with(&["max_retries"], json!(2)));
    let ts: Vec<_> = [a, b].into_iter().map(|t| std::thread::spawn(move || policy::authorize(&t, |_| Ok(())))).collect();
    let hashes: Vec<String> = ts.into_iter().map(|t| t.join().unwrap().unwrap()).collect();
    for h in &hashes { assert!(policy::get(h).is_ok(), "{h}"); }
    assert_eq!(hashes.len(), 2);
    drop(w);
}
#[test]
fn a_program_not_proved_for_its_tool_arguments_does_not_run_a_role_that_denies_a_class() {
    let w = world();
    let said = |v: serde_json::Value| sw::store::files::write_json(&sw::store::files::data_dir().join("versions.json"), &json!({ "claude": v })).unwrap();
    let at = sw::clock::now();
    // Older, not a version, empty, not installed: none is proof, and each is refused (before a claim or a launch: `launch::deny`).
    for (what, v, says) in [("older", json!({ "v": "2.1.300", "at": at, "found": true }), "is not at least 2.1.348"), ("not a version", json!({ "v": "garbage", "at": at, "found": true }), "is not at least"),
        ("a prerelease it cannot read", json!({ "v": "2.1.x", "at": at, "found": true }), "is not at least"), ("empty", json!({ "v": "", "at": at, "found": true }), "cannot be read"), ("not installed", json!({ "v": "", "at": at, "found": false }), "cannot be read")] {
        said(v);
        assert!(sw::agents::tools::too_old("claude").contains(says), "{what}: {}", sw::agents::tools::too_old("claude"));
    }
    said(json!({ "v": "2.1.348", "at": at, "found": true }));
    assert_eq!(sw::agents::tools::too_old("claude"), "");
    said(json!({ "v": "3.0.0", "at": at, "found": true }));
    assert_eq!(sw::agents::tools::too_old("claude"), "");
    assert_eq!(sw::agents::tools::too_old("codex"), "", "no entry, no floor: it has no arguments to be old");
    // A role that denies nothing never asks: it runs on any version.
    said(json!({ "v": "", "at": at, "found": false }));
    assert!(sw::policy::launch::tools(&sw::store::tasks::get(&w.add("By hand")).unwrap(), "claude").unwrap().is_empty());
    drop(w);
}
#[test]
fn a_policy_without_protected_base_keeps_the_hash_it_had_before_the_field_existed() {
    let p = Policy::parse(r#"{"schema_version":1,"roles":{"a":{"writes":true}},"max_retries":1}"#).unwrap();
    assert!(serde_json::to_value(&p).unwrap().get("protected_base").is_none(), "false is left out of the canonical form");
    assert_eq!(p.hash(), "sha256:315522cbc4fb5faf9e94cf749c5c6d69ffb796882ed14a3ac8b741785f23f3df", "the hash a binary without the field gave it (an authorization made then still holds)");
    let on = Policy::parse(r#"{"schema_version":1,"roles":{"a":{"writes":true}},"protected":["t"],"protected_base":true}"#).unwrap();
    assert!(serde_json::to_value(&on).unwrap()["protected_base"].as_bool().unwrap());
}
