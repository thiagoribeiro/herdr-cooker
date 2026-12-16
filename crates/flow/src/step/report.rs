//! What `agent run|status|cancel` print and exit with: one JSON object, `schema_version` 1, and a code that tells the operational
//! end from the semantic one. Technically done is not approved (10); a step that needs a person (42), whose state or cancel is not
//! known (43) or that was let go while it works (45) is never a success. Nothing is read from a terminal.
use super::cancel::Settled;
use crate::exec::record::Step;
use crate::exec::status::{Cancel, Outcome, Status};
use crate::json::*;

pub const SCHEMA: u64 = 1;
/// Why a person is needed, in a line (None: nobody is).
fn why(s: &Step, row_msg: &str) -> Option<String> {
    Some(match (s.status, s.cancel) {
        (_, Cancel::Requested | Cancel::Unknown) => "the cancel is not confirmed: the work is not proved to have stopped, and its unit and the steps after it stay blocked".into(),
        (Status::NeedsHuman, _) => format!("the step waits for a person{}", if row_msg.is_empty() { String::new() } else { format!(": {row_msg}") }),
        (Status::Unknown, _) => "its state cannot be told: nothing is launched again; look at its pane, then end its work yourself".into(),
        _ => return None,
    })
}
pub fn exit_code(s: &Step) -> i32 {
    match (s.status, s.outcome, s.cancel) {
        (Status::Cancelled, ..) => 44,
        (_, _, Cancel::Requested | Cancel::Unknown) | (Status::Unknown, ..) => 43,
        (Status::NeedsHuman, ..) => 42,
        (Status::Completed, Some(Outcome::Approved), _) => 0,
        (Status::Completed, ..) => 10,
        (Status::Failed | Status::TimedOut, ..) => 1,
        _ => 45, // not over: the wrapper let go of a step that works
    }
}
pub fn json(d: &Settled) -> Value {
    let s = &d.step;
    let row_msg = super::mark::row_of(&s.at()).map(|t| t.t("msg")).unwrap_or_default();
    let mut o = json!({ "schema_version": SCHEMA, "run_id": s.run_id, "step_id": s.step_id, "iteration": s.iteration, "attempt": s.attempt,
        "status": s.status, "outcome": s.outcome, "cancel": s.cancel, "session_id": s.session,
        "artifacts": s.outputs.iter().map(|e| &e.name).collect::<Vec<_>>(), "intervention": why(s, &row_msg).map(|w| json!({ "why": w, "needs": d.needs })) });
    if let Some(u) = &s.usage { o["input_tokens"] = json!(u.input_tokens); o["output_tokens"] = json!(u.output_tokens); }
    o
}
