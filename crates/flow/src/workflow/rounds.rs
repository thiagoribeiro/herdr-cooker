//! The rounds of a run are the contract's own iterations of the workflow's first step: the round a run is in is the latest iteration
//! of that step with a record, and a new one is made only by `policy::decide::next_round` (its compare-and-set, its `max_rounds`),
//! never by a wrapper. A person's feedback is a file kept by hash under the run, handed to the next round as an input.
use crate::err::Res;
use crate::exec::begin::{latest, steps_of};
use crate::exec::hash::of_bytes;
use crate::exec::ids::Key;
use crate::exec::record::{Entry, Step};
use crate::store::files::write_first;
use std::path::PathBuf;

/// The round a run is in (0 before the first step has a record).
pub fn current(run: &str, root: &str) -> Res<u32> { Ok(steps_of(run)?.iter().filter(|s| s.step_id == root).map(|s| s.iteration).max().unwrap_or(0)) }
/// The round a person decides on: the current one, or the one before it when the next was made (by an earlier decision) and its first
/// step has not been launched yet: asking again then finds that round and goes on with the engine, never makes another.
pub fn deciding(run: &str, root: &str) -> Res<u32> {
    let now = current(run, root)?;
    let waiting = now > 0 && root_of(run, root, now)?.is_some_and(|s| s.status == crate::exec::status::Status::Planned);
    Ok(if waiting { now - 1 } else { now })
}
/// The first step of a round, as its latest attempt is.
pub fn root_of(run: &str, root: &str, round: u32) -> Res<Option<Step>> { latest(&Key::new(run, root, round)?) }
/// The pushbacks of a human the engine is at in this round (the first step's identity says it).
pub fn pushbacks(root: &Step) -> u64 { root.spec.params.get("pushback").and_then(|v| v.as_u64()).unwrap_or(0) }
fn file(run: &str, round: u32) -> Res<PathBuf> { Ok(super::dir(run)?.join("feedback").join(format!("{round}.md"))) }
/// Keeps a person's words for a round once (the same words again find them; others for the same round are refused).
pub fn keep_feedback(run: &str, round: u32, bytes: &[u8]) -> Res<(Entry, PathBuf)> {
    let f = file(run, round)?;
    if let Some(d) = f.parent() { std::fs::create_dir_all(d)?; }
    write_first(&f, bytes, Some(0o444))?;
    feedback(run, round)?.filter(|(e, _)| e.sha == of_bytes(bytes)).ok_or_else(|| crate::err::Error::refused(format!("round {round} of run {run} already has other feedback")))
}
pub fn feedback(run: &str, round: u32) -> Res<Option<(Entry, PathBuf)>> {
    let f = file(run, round)?;
    match std::fs::read(&f) { Ok(b) => Ok(Some((Entry { name: "feedback.md".into(), sha: of_bytes(&b), size: b.len() as u64 }, f))), Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None), Err(e) => Err(e.into()) }
}
