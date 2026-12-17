//! What a step of a workflow is handed, as the contract's input entries (a name, a hash, a size) and where each file is: the run's
//! intent (as snapshotted, checked), a person's feedback of the round, a check's report, and the published outputs of the round's
//! steps. Only the names its role takes are offered. A producer's own gate is read again when the step starts (`policy::gate`).
use super::{check, rounds, snap::Start};
use crate::err::Res;
use crate::exec::begin::steps_of;
use crate::exec::hash::hex_of;
use crate::exec::policy::Role;
use crate::exec::record::{Entry, Step};
use crate::exec::status::Status;
use std::path::PathBuf;

pub struct Input { pub entry: Entry, pub path: PathBuf }
fn outputs(run: &str) -> Res<Vec<Step>> {
    let mut steps = steps_of(run)?;
    steps.retain(|s| s.status == Status::Completed);
    steps.sort_by_key(|s| (s.iteration, s.updated_at));
    Ok(steps)
}
/// New requests take inputs from this round. Prepared attempts can look back, using the exact entry they recorded.
fn find(st: &Start, made: &[Step], round: u32, name: &str, expected: Option<&Entry>) -> Res<Option<Input>> {
    let matches = |entry: &Entry| entry.name == name && expected.is_none_or(|want| want == entry);
    if name == "intent.md" {
        let bytes = st.read(name)?;
        let entry = Entry::from_bytes(name, &bytes);
        return Ok(matches(&entry).then_some(Input { entry, path: super::snap::snap(&st.run)?.join(name) }));
    }
    let first = if expected.is_some() { 0 } else { round };
    let report = name.strip_suffix("-report.json");
    if name == "feedback.md" || report.is_some() {
        for r in (first..=round).rev() {
            let input = match report {
                Some(check) => check::report(&st.run, check, r)?,
                None => rounds::feedback(&st.run, r)?.map(|(entry, path)| Input { entry, path }),
            };
            if let Some(i) = input.filter(|i| matches(&i.entry)) { return Ok(Some(i)); }
        }
        return Ok(None);
    }
    let found = made.iter().rev().filter(|s| (first..=round).contains(&s.iteration))
        .find_map(|s| s.outputs.iter().find(|e| matches(e)).map(|e| (s, e)));
    let Some((step, entry)) = found else { return Ok(None) };
    let at = step.at();
    crate::exec::manifest::verify(&at, entry)?;
    Ok(Some(Input { path: at.artifacts().join(hex_of(&entry.sha)?), entry: entry.clone() }))
}
pub fn for_role(st: &Start, role: &Role, round: u32) -> Res<Vec<Input>> {
    let made = outputs(&st.run)?;
    let mut out = vec![];
    for name in &role.inputs {
        if let Some(i) = find(st, &made, round, name, None)? { out.push(i); }
    }
    Ok(out)
}
pub fn for_spec(st: &Start, expected: &[Entry], round: u32) -> Res<Vec<Input>> {
    let made = outputs(&st.run)?;
    expected.iter().map(|e| find(st, &made, round, &e.name, Some(e))?
        .ok_or_else(|| crate::err::Error::refused(format!("input `{}` is missing or differs from its recorded hash", e.name)))).collect()
}
/// The prompt: the role's words, then the files it reads.
pub fn prompt(words: &[u8], inputs: &[Input]) -> String {
    let mut p = String::from_utf8_lossy(words).into_owned();
    if !inputs.is_empty() { p.push_str("\n\nFiles to read (read-only):\n"); for i in inputs { p.push_str(&format!("- {}: {}\n", i.entry.name, i.path.display())); } }
    p
}
