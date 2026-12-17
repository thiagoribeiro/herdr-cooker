//! What the Cooker asks of a workflow engine, and nothing more: put a run in the queue, say what it is now, stop it, run a step and
//! what follows it again, answer a human step. The engine owns the graph and the run's state; this is the whole surface, so a
//! test's engine is a few lines and no scheduler of ours grows behind it. The run's id is the Cooker's, never the engine's.
use crate::err::Res;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub struct StepView {
    pub name: String,
    pub status: String,
    #[serde(default)] pub error: String,
    #[serde(default)] pub stdout: String,
}
/// A run as the engine says it (its own words, mapped by `project.rs`).
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub struct RunView { pub status: String, #[serde(default)] pub steps: Vec<StepView> }
/// A retry can be refused before it runs, or leave the engine's answer uncertain.
#[derive(Debug)]
pub enum RetryError { Refused(String), Unknown(String) }
pub trait Engine {
    /// A run of this DAG file (the run's snapshot), queued under the Cooker's id. The scheduler runs it, tied to no terminal.
    fn enqueue(&self, dag: &Path, run: &str) -> Res<()>;
    /// `Ok(None)`: the engine answers that it has no such run. An engine that cannot be asked is an error, never `None`.
    fn status(&self, dag: &Path, run: &str) -> Res<Option<RunView>>;
    /// Asks the run to stop (its steps get SIGTERM).
    fn stop(&self, dag: &Path, run: &str) -> Res<()>;
    /// Runs `step` and everything after it again in the same run (the engine's retry: it makes no attempt of the Cooker's).
    fn retry(&self, dag: &Path, run: &str, step: &str) -> Result<(), RetryError>;
    fn complete(&self, dag: &Path, run: &str, step: &str) -> Res<()>;
    /// Back to the step the human step rewinds to; refused unless the run is at push-back iteration `expected`.
    fn push_back(&self, dag: &Path, run: &str, step: &str, expected: u32) -> Res<()>;
}
