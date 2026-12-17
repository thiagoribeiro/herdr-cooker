//! Workflows run by an engine (Dagu, a separate pinned program) on top of the execution contract: the engine owns the graph and the
//! run's state, the Cooker owns steps, sessions, attempts, artifacts, policy and budget. Nothing here is a scheduler: a run's
//! status is read from both and never stored. The commands are `herdr-cooker workflow …` (docs/workflow-engine.md).
pub mod catalog;
pub mod check;
pub mod dagu;
pub mod control;
pub mod decide;
pub mod effect;
pub mod engine;
pub mod inputs;
pub mod pin;
pub mod project;
pub mod rounds;
pub mod runs;
pub mod snap;
pub mod start;
pub mod step;
pub mod target;
pub mod yaml;

use crate::err::Res;
use crate::exec::ids::check;
use crate::store::files::data_dir;
use std::path::PathBuf;

/// Everything the Cooker keeps of one workflow run, apart from the contract's own records: its start, snapshot, effects, checks, approval.
pub fn dir(run: &str) -> Res<PathBuf> { check("run id", run)?; Ok(root().join(run)) }
/// The folder of all of them (and of the trust record): the board's own, read-only to a step's agent.
pub fn root() -> PathBuf { data_dir().join("workflow") }
