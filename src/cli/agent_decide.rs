//! `herdr-cooker agent decide`: what may follow a step under its authorized policy (flow/policy/decide.rs), as one JSON object. Without
//! `--apply` it only says; with it, a retry, a fallback or a fix makes the attempt or round (and a repeat finds it): the only way one is
//! made, so an engine's own retry cannot add an attempt or pass a limit. Exit: 0 proceed, 20 retry, 21 fallback, 22 fix, 42 a person, 46 stop, 2 refused.
use super::agent::step_ref;
use super::flags::Args;
use crate::err::Res;
use crate::json::*;
use crate::policy::decide::{apply, decide, Decision};

fn code(d: &Decision) -> i32 { match d { Decision::Proceed => 0, Decision::Retry => 20, Decision::Fallback(_) => 21, Decision::Fix => 22, Decision::Human(_) => 42, Decision::Stop(_) => 46 } }
fn run(a: &Args) -> Res<(Value, i32)> {
    let s = crate::exec::record::must(&step_ref(a)?)?;
    let (d, next) = if a.flags.b("apply") { apply(&s, a.flags.so("redo"))? } else { (decide(&s), None) };
    let out = json!({ "schema_version": 1, "run_id": s.run_id, "step_id": s.step_id, "iteration": s.iteration, "attempt": s.attempt, "decision": d.name(), "why": d.why(), "applied": next.is_some(), "run_tokens": crate::policy::spend::used(&s.run_id),
        "next": next.map(|n| json!({ "step_id": n.key.step, "iteration": n.key.iteration, "attempt": n.attempt })) });
    Ok((out, code(&d)))
}
pub fn main(a: &Args) -> i32 {
    match run(a) { Ok((out, code)) => { println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default()); code } Err(e) => { eprintln!("{}", e.msg); 2 } }
}
