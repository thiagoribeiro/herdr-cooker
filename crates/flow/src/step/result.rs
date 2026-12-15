//! A step's result: one file, in a folder of the attempt's own under its worktree, that says which attempt it is for and
//! what the agent concluded. Another attempt's file, another identity, a cut or unknown field is no result.
use crate::err::Res;
use crate::exec::ids::Ref;
use crate::exec::record::Step;
use crate::exec::safe_open::open;
use crate::exec::status::Outcome;
use std::io::Read;
use std::path::Path;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope { schema_version: u64, run_id: String, step_id: String, iteration: u32, attempt: u32, identity_hash: String, outcome: Outcome }
const MAX: u64 = 1 << 20;
/// Where the attempt's files are, under its worktree.
pub fn dir(r: &Ref) -> String { format!(".herdr-cooker/step/{}/{}/{}-{}", r.key.run, r.key.step, r.key.iteration, r.attempt) }
/// What the agent concluded, when its result is this attempt's and well formed.
pub fn read(s: &Step, worktree: &Path) -> Res<Outcome> {
    let mut text = String::new();
    open(worktree, &format!("{}/result.json", dir(&s.at())))?.take(MAX).read_to_string(&mut text)?;
    let e: Envelope = serde_json::from_str(&text).map_err(|e| crate::err::Error::refused(format!("result.json is not a result: {e}")))?;
    let mine = (e.schema_version, e.run_id.as_str(), e.step_id.as_str(), e.iteration, e.attempt, e.identity_hash.as_str()) == (1, s.run_id.as_str(), s.step_id.as_str(), s.iteration, s.attempt, s.identity_hash.as_str());
    if !mine { crate::refuse!("result.json is not this attempt's ({}/{} #{}-{}, its identity hash): a result of another attempt counts for nothing", s.run_id, s.step_id, s.iteration, s.attempt); }
    Ok(e.outcome)
}
