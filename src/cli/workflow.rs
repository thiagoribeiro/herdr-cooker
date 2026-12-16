//! `herdr-cooker workflow list|validate|trust|start|status|inspect|cancel|retry|decide|settle`, and the three commands a workflow's
//! DAG runs for the engine: `step` (an agent step), `check` (a deterministic one) and `verify` (the last, after the human). Writing ones
//! are the human's (autopilot/allow.rs). The wrappers print one JSON object and exit by `agent run`'s codes, so the engine sees a
//! success only for an approved step (docs/workflow-engine.md). Everything else is `(value, words)` like the other commands.
use super::flags::Args;
use super::context_folder;
use crate::err::Res;
use crate::json::*;
use crate::step::drive::{asked, watch_signals, Ask};
use crate::step::report;
use crate::workflow::{catalog::{self, Origin}, check, control, dagu, decide, effect, project, snap::Start, start, step};
use std::path::{Path, PathBuf};

fn sub(a: &Args) -> &str { a.pos.get(1).map(String::as_str).unwrap_or("list") }
pub fn wrapped(a: &Args) -> bool { ["step", "check", "verify"].contains(&sub(a)) }
fn repo(a: &Args) -> PathBuf { a.flags.so("repo").map(PathBuf::from).unwrap_or_else(|| crate::store::repos::primary_root(&context_folder())) }
fn need<'a>(a: &'a Args, n: usize, what: &str) -> Res<&'a str> { a.pos.get(n).map(String::as_str).ok_or_else(|| crate::err::Error::refused(format!("workflow {} needs {what}", sub(a)))) }
fn flag<'a>(a: &'a Args, k: &str) -> Res<&'a str> { a.flags.so(k).ok_or_else(|| crate::err::Error::refused(format!("workflow {} needs --{k}", sub(a)))) }
fn from(a: &Args) -> Res<Origin> { Origin::of(a.flags.so("from").unwrap_or("global")) }
/// The wrappers: their own exit codes (0 approved, 10 not approved, 1 failed, 42 a person, 43 not known, 44 stopped).
pub fn wrapper(a: &Args) -> i32 {
    let (run, name) = (need(a, 2, "RUN").map(String::from), need(a, 3, "STEP").map(String::from));
    let (Ok(run), Ok(name)) = (run, name) else { eprintln!("workflow {} RUN STEP", sub(a)); return 2 };
    watch_signals();
    let stop = || asked() != Ask::Go;
    let done = |code: i32, what: &str, why: String| { println!("{}", serde_json::to_string_pretty(&json!({ "schema_version": 1, "run": run, "step": name, "result": what, "why": why })).unwrap_or_default()); code };
    match sub(a) {
        "step" => match step::run(&run, &name, a.flags.so("role").unwrap_or(""), &asked) {
            Ok(Some(d)) => { println!("{}", serde_json::to_string_pretty(&report::json(&d)).unwrap_or_default()); report::exit_code(&d.step) }
            Ok(None) => done(44, "stopped", "the run was asked to stop: nothing was started".into()),
            Err(e) => { eprintln!("{}", e.msg); done(43, "not_run", e.msg) }
        },
        "check" => match check::wrapper(&run, &name, &stop) {
            Ok(r) => { let (code, said) = (r.code(), format!("{r:?}")); done(code, &said, String::new()) }
            Err(e) => { eprintln!("{}", e.msg); done(43, "not_run", e.msg) }
        },
        _ => match decide::verify(&run) {
            Ok(Ok(())) => done(0, "approved", "what was approved is what is there".into()),
            Ok(Err(w)) => done(1, "not_approved", w),
            Err(e) => { eprintln!("{}", e.msg); done(43, "not_run", e.msg) }
        },
    }
}
fn said(v: Value) -> Res<(Value, String)> { Ok((v, String::new())) }
pub fn command(a: &Args) -> Res<(Value, String)> {
    let r = repo(a);
    match sub(a) {
        "list" => { let all = catalog::list(&r); said(json!(all)) }
        "validate" => {
            let e = catalog::load(from(a)?, &r, need(a, 2, "NAME")?)?;
            said(json!({ "name": e.name, "from": e.dag.name, "definition": e.hash(), "trusted": e.trusted(&r)?, "steps": e.dag.steps.iter().map(|s| json!({ "step": s.name, "command": crate::workflow::yaml::command_of(s), "depends": s.depends })).collect::<Vec<_>>(), "checks": e.checks }))
        }
        "trust" => { let e = catalog::load(Origin::Repo, &r, need(a, 2, "NAME")?)?; catalog::trust(&r, &e)?; said(json!({ "name": e.name, "from": "repo", "trusted": true, "files": e.files })) }
        "start" => {
            let eng = dagu::Dagu::new()?;
            let q = start::Asked { run: flag(a, "run")?, name: need(a, 2, "NAME")?, from: from(a)?, repo: &r, policy: flag(a, "policy")?, intent: Path::new(flag(a, "intent")?) };
            said(start::start(&eng, &q)?)
        }
        "status" | "inspect" => {
            let run = need(a, 2, "RUN")?;
            let eng = dagu::engine_or_missing();
            let mut v = match project::load(run) { Ok((st, dag)) => project::project(&st, &dag, eng.as_ref())?, Err(e) => json!({ "run": run, "state": "unknown", "why": e.msg }) };
            if sub(a) == "inspect" { v["start"] = serde_json::to_value(Start::load(run)?).unwrap_or_default(); v["dag"] = json!(crate::workflow::snap::snap(run)?.join("dag.yaml")); }
            said(v)
        }
        "cancel" => said(control::cancel(&dagu::Dagu::new()?, need(a, 2, "RUN")?)?),
        "retry" => said(control::retry(&dagu::Dagu::new()?, need(a, 2, "RUN")?, need(a, 3, "STEP")?)?),
        "decide" => {
            let (eng, run) = (dagu::Dagu::new()?, need(a, 2, "RUN")?);
            said(match need(a, 3, "approve, push-back, fix or reject")? {
                "approve" => decide::approve(&eng, run)?, "fix" => decide::fix(&eng, run)?, "reject" => decide::reject(&eng, run)?,
                "push-back" => decide::push_back(&eng, run, Path::new(flag(a, "feedback")?))?,
                other => crate::refuse!("workflow decide takes approve, push-back, fix or reject, not `{other}`"),
            })
        }
        "settle" => {
            let (run, key) = (need(a, 2, "RUN")?, need(a, 3, "EFFECT")?);
            let happened = match need(a, 4, "happened or not-happened")? { "happened" => true, "not-happened" => false, o => crate::refuse!("settle takes happened or not-happened, not `{o}`") };
            let _ = effect::state(run, key)?;
            said(control::settle(run, key, happened)?)
        }
        other => crate::fail!("workflow takes list, validate, trust, start, status, inspect, cancel, retry, decide or settle, not `{other}`"),
    }
}
