//! What an execution can be: its operational status (is the work running, over, or unknown?), its semantic outcome (what
//! the work concluded), its cancel state, and the proof that its work has stopped. The table of which status may follow
//! which is here and nowhere else. Terminal is not safe: only a proof of the end frees a unit or allows a new attempt.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status { Planned, Launching, Running, NeedsHuman, Unknown, Completed, Failed, Cancelled, TimedOut }
/// What the work concluded. Only a `completed` execution has one, and it has one always: technically done is not approved.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome { Approved, ChangesRequired, Inconclusive }
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cancel { None, Requested, Confirmed, Unknown }
/// How the end of the work is known. `Result` is the agent's own end and fits only `completed`; `Operator` is a human
/// who says so (it names who, and is only taken for an `unknown` execution): the contract cannot check it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProofKind { Result, CancelConfirmed, SessionGone, NeverStarted, Operator }
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proof { pub kind: ProofKind, pub source: String, pub at: i64, #[serde(default, skip_serializing_if = "Option::is_none")] pub by: Option<String> }

use Status::*;
impl Status {
    /// Nothing more is decided about this execution (its late evidence may still be added).
    pub fn terminal(self) -> bool { matches!(self, Completed | Failed | Cancelled | TimedOut) }
    /// The statuses `self` may be followed by.
    pub fn next(self) -> &'static [Status] {
        match self {
            Planned => &[Launching, Failed, Cancelled],
            Launching => &[Running, Unknown, Failed, TimedOut, Cancelled],
            Running => &[Completed, Failed, TimedOut, NeedsHuman, Unknown, Cancelled],
            NeedsHuman => &[Running, Completed, Failed, TimedOut, Unknown, Cancelled],
            Unknown => &[Running, Completed, Failed, TimedOut, Cancelled],
            Completed | Failed | Cancelled | TimedOut => &[],
        }
    }
}
impl Proof {
    pub fn new(kind: ProofKind, source: &str) -> Proof { Proof { kind, source: source.into(), at: crate::clock::now(), by: None } }
    /// Whether this proof can end an execution that is, or is becoming, `to`.
    pub fn fits(&self, to: Status) -> bool {
        match (self.kind, to) {
            (ProofKind::Result, s) => s == Completed,
            (ProofKind::CancelConfirmed, s) => matches!(s, Cancelled | Failed | TimedOut),
            (ProofKind::NeverStarted, s) => matches!(s, Failed | Cancelled),
            (ProofKind::SessionGone | ProofKind::Operator, s) => matches!(s, Failed | TimedOut | Cancelled),
        }
    }
}
