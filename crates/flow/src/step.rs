//! Steps of the execution contract (sw-core `exec`) run by a visible agent: a step attempt is a task row with a `step`
//! mark, so launch, hooks, transcript, worktree, admission and the board are the task's own. What differs is the end: a
//! step's turn ends in a validated result and published outputs, never in the finish line's delivery (docs/execution-steps.md).
pub mod cancel;
pub mod census;
pub mod drive;
pub mod end;
pub mod evidence;
pub use crate::exec::mark;
pub mod report;
pub mod request;
pub mod result;
pub mod settle;
pub mod start;
pub mod window;
pub mod words;
