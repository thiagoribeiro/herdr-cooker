//! What a step of a workflow is handed, as the contract's input entries (a name, a hash, a size) and where each file is: the run's
//! intent (as snapshotted, checked), a person's feedback of the round, a check's report, and the published outputs of the round's
//! steps. Only the names its role takes are offered. A producer's own gate is read again when the step starts (`policy::gate`).
use super::{check, rounds, snap::Start};
use crate::err::Res;
use crate::exec::begin::steps_of;
use crate::exec::hash::{hex_of, of_bytes};
use crate::exec::policy::Role;
use crate::exec::record::Entry;
use crate::exec::status::Status;
use std::path::PathBuf;

pub struct Input { pub entry: Entry, pub path: PathBuf }
fn one(st: &Start, name: &str, round: u32) -> Res<Option<Input>> {
    let run = &st.run;
    if name == "intent.md" { let b = st.read("intent.md")?; return Ok(Some(Input { entry: Entry { name: name.into(), sha: of_bytes(&b), size: b.len() as u64 }, path: super::snap::snap(run)?.join("intent.md") })); }
    if name == "feedback.md" { return Ok(rounds::feedback(run, round)?.map(|(entry, path)| Input { entry, path })); }
    if let Some(c) = name.strip_suffix("-report.json") { return check::report(run, c, round); }
    // the newest finished step of this round that published it
    let mut made: Vec<_> = steps_of(run)?.into_iter().filter(|s| s.iteration == round && s.status == Status::Completed).collect();
    made.sort_by_key(|s| s.updated_at);
    Ok(made.iter().rev().find_map(|s| s.outputs.iter().find(|e| e.name == name).map(|e| (s, e.clone())))
        .map(|(s, e)| Input { path: s.at().artifacts().join(hex_of(&e.sha).unwrap_or("")), entry: e }))
}
pub fn for_role(st: &Start, role: &Role, round: u32) -> Res<Vec<Input>> {
    let mut out = vec![];
    for n in &role.inputs { if let Some(i) = one(st, n, round)? { out.push(i); } }
    Ok(out)
}
/// The prompt: the role's words, then the files it reads.
pub fn prompt(words: &[u8], inputs: &[Input]) -> String {
    let mut p = String::from_utf8_lossy(words).into_owned();
    if !inputs.is_empty() { p.push_str("\n\nFiles to read (read-only):\n"); for i in inputs { p.push_str(&format!("- {}: {}\n", i.entry.name, i.path.display())); } }
    p
}
