//! What a gate relies on: a fingerprint of the bytes of a unit's worktree (every tracked file, every untracked file git does not
//! ignore, each symbolic link by its target, never followed, plus `HEAD`), taken before a step runs (the baseline) and after it
//! (the approval). It reads the bytes, not `git status`: two edits of one dirty file are two fingerprints. The only thing left
//! out is the run's own artifacts folder. Files git ignores are not in it. Records are durable files beside the step's.
use super::hash::{of_reader, of_value};
use super::ids::Ref;
use super::policy::tree_path;
use super::record::Entry;
use super::safe_open::open;
use crate::err::Res;
use crate::json::*;
use crate::store::files::{load_obj, write_json_durable};
use crate::store::repos::{git_cmd, git_out};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Stdio;

/// The fingerprint: `HEAD`, the whole tree (one hash) and each protected file (named, so a refusal can say which).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Print { pub head: String, pub tree: String, pub protected: BTreeMap<String, String> }
/// The run's own artifacts: the one place a step may write that is no part of the unit.
pub fn own(run: &str) -> String { format!(".herdr-cooker/step/{run}/") }
fn listed(root: &Path, spec: &[String]) -> Res<Vec<String>> {
    let mut c = git_cmd();
    c.args(["ls-files", "-z", "--cached", "--others", "--exclude-standard", "--"]).args(spec).current_dir(root).stdin(Stdio::null());
    let out = c.output()?;
    if !out.status.success() { crate::fail!("git ls-files: {}", String::from_utf8_lossy(&out.stderr).trim()); }
    let mut v: Vec<String> = out.stdout.split(|b| *b == 0).filter(|n| !n.is_empty()).map(|n| String::from_utf8_lossy(n).into_owned()).collect();
    v.sort(); v.dedup();
    Ok(v)
}
/// One file as it is: its bytes (the file that was opened, no link followed on the way), or its link target, or that it is gone.
fn entry(root: &Path, rel: &str) -> Res<String> {
    let Ok(m) = std::fs::symlink_metadata(root.join(rel)) else { return Ok("gone".into()) };
    if m.file_type().is_symlink() { return Ok(format!("link:{}", std::fs::read_link(root.join(rel))?.display())); }
    if m.is_dir() { return Ok("dir".into()); } // a submodule: its own content is not read
    let mut f = open(root, rel)?;
    let mode = f.metadata()?.permissions().mode() & 0o111 != 0;
    Ok(format!("file:{}:{}", mode, of_reader(&mut f)?))
}
fn hashed(root: &Path, spec: &[String], skip: &str) -> Res<BTreeMap<String, String>> {
    let mut m = BTreeMap::new();
    for rel in listed(root, spec)? { if skip.is_empty() || !rel.starts_with(skip) { let e = entry(root, &rel)?; m.insert(rel, e); } }
    Ok(m)
}
/// Each protected path (a folder is every file under it) as it is: they must exist.
pub fn protected_of(root: &Path, protected: &[String], run: &str) -> Res<BTreeMap<String, String>> {
    let skip = own(run);
    let mut prot = BTreeMap::new();
    for p in protected {
        tree_path(p)?;
        if std::fs::symlink_metadata(root.join(p)).is_err() { crate::refuse!("protected path `{p}` is not in the worktree"); }
        prot.extend(hashed(root, std::slice::from_ref(p), &skip)?);
        if std::fs::symlink_metadata(root.join(p))?.file_type().is_symlink() { prot.insert(p.clone(), entry(root, p)?); }
    }
    Ok(prot)
}
/// The fingerprint of the worktree now.
pub fn take(root: &Path, protected: &[String], run: &str) -> Res<Print> {
    let tree = of_value(&serde_json::to_value(hashed(root, &[], &own(run))?)?);
    Ok(Print { head: git_out(root, &["rev-parse", "HEAD"])?, tree, protected: protected_of(root, protected, run)? })
}
/// Why `now` is not `then`, in a few words; None when they are the same.
pub fn changed(then: &Print, now: &Print) -> Option<String> {
    if let Some(k) = then.protected.keys().chain(now.protected.keys()).find(|k| then.protected.get(*k) != now.protected.get(*k)) { return Some(format!("protected file `{k}` changed")); }
    if then.head != now.head { return Some(format!("HEAD moved from {} to {}", &then.head[..then.head.len().min(10)], &now.head[..now.head.len().min(10)])); }
    (then.tree != now.tree).then(|| "files of the unit changed".into())
}
/// What the gate approved: the fingerprint after the step, and the hashes of what it took and made.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Approval { pub schema_version: u64, pub print: Print, pub inputs: Vec<Entry>, pub outputs: Vec<Entry>, pub at: i64 }
fn read<T: serde::de::DeserializeOwned>(r: &Ref, name: &str) -> Res<Option<T>> {
    let Some(o) = load_obj(&r.dir().join(name))? else { return Ok(None) };
    Ok(Some(serde_json::from_value(Value::Object(o)).map_err(|e| crate::err::Error::refused(format!("{name} of {}/{} does not fit: {e}", r.key.run, r.key.step)))?))
}
fn write<T: Serialize>(r: &Ref, name: &str, v: &T) -> Res<()> { write_json_durable(&r.dir().join(name), &serde_json::to_value(v)?) }
/// The baseline of an attempt, taken before it runs: the first one written is the one that counts (a repeat reads it).
pub fn baseline(r: &Ref, take_now: impl FnOnce() -> Res<Print>) -> Res<Print> {
    if let Some(p) = read::<Print>(r, "baseline.json")? { return Ok(p); }
    let p = take_now()?;
    write(r, "baseline.json", &p)?;
    Ok(p)
}
pub fn baseline_of(r: &Ref) -> Res<Option<Print>> { read(r, "baseline.json") }
/// The approval, written once: a second `seal` of the same attempt reads the first.
pub fn seal(r: &Ref, a: Approval) -> Res<Approval> {
    if let Some(old) = read::<Approval>(r, "approval.json")? { return Ok(old); }
    write(r, "approval.json", &a)?;
    Ok(a)
}
pub fn approval_of(r: &Ref) -> Res<Option<Approval>> { read(r, "approval.json") }
