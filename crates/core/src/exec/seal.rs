//! What a gate relies on: a fingerprint of the bytes of a unit's worktree (every tracked file, every untracked file git does not
//! ignore, each symbolic link by its target, never followed, plus `HEAD`), taken before a step runs (the baseline) and after it
//! (the approval). It reads the bytes, not `git status`: two edits of one dirty file are two fingerprints. Left out of the tree:
//! the run's own artifacts folder and what git ignores. A protected path is read from the disk itself, every file and folder under
//! it with its bytes and permissions, ignored or not, and nothing is left out of it. Records are durable files beside the step's.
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
fn listed(root: &Path) -> Res<Vec<String>> {
    let mut c = git_cmd();
    c.args(["ls-files", "-z", "--cached", "--others", "--exclude-standard"]).current_dir(root).stdin(Stdio::null());
    let out = c.output()?;
    if !out.status.success() { crate::fail!("git ls-files: {}", String::from_utf8_lossy(&out.stderr).trim()); }
    let mut v: Vec<String> = out.stdout.split(|b| *b == 0).filter(|n| !n.is_empty()).map(|n| String::from_utf8_lossy(n).into_owned()).collect();
    v.sort(); v.dedup();
    Ok(v)
}
/// One file as it is: its bytes and permissions (the file that was opened, no link followed on the way), or its link target, or that
/// it is gone. A folder is its permissions.
fn entry(root: &Path, rel: &str) -> Res<String> {
    let Ok(m) = std::fs::symlink_metadata(root.join(rel)) else { return Ok("gone".into()) };
    if m.file_type().is_symlink() { return Ok(format!("link:{}", std::fs::read_link(root.join(rel))?.display())); }
    if m.is_dir() { return Ok(format!("dir:{:o}", m.permissions().mode() & 0o7777)); }
    let mut f = open(root, rel)?;
    let mode = f.metadata()?.permissions().mode() & 0o7777;
    Ok(format!("file:{:o}:{}", mode, of_reader(&mut f)?))
}
/// What the unit holds, but for the run's own artifacts: what git lists (tracked, and untracked not ignored).
fn tree_of(root: &Path, skip: &str) -> Res<BTreeMap<String, String>> {
    let mut m = BTreeMap::new();
    for rel in listed(root)? { if !rel.starts_with(skip) { let e = entry(root, &rel)?; m.insert(rel, e); } }
    Ok(m)
}
/// A protected path and all under it, read from the disk itself: git ignoring a file, or the run's own folder, leaves nothing out.
fn walk(root: &Path, rel: &str, out: &mut BTreeMap<String, String>) -> Res<()> {
    out.insert(rel.to_string(), entry(root, rel)?);
    if !std::fs::symlink_metadata(root.join(rel))?.is_dir() { return Ok(()); }
    let mut names: Vec<String> = std::fs::read_dir(root.join(rel))?.map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned())).collect::<Result<_, _>>()?;
    names.sort();
    for n in names { if n != ".git" { walk(root, &format!("{rel}/{n}"), out)?; } }
    Ok(())
}
/// Each protected path (a folder is every entry under it) as it is: they must exist.
pub fn protected_of(root: &Path, protected: &[String]) -> Res<BTreeMap<String, String>> {
    let mut prot = BTreeMap::new();
    for p in protected {
        tree_path(p)?;
        if std::fs::symlink_metadata(root.join(p)).is_err() { crate::refuse!("protected path `{p}` is not in the worktree"); }
        walk(root, p, &mut prot)?;
    }
    Ok(prot)
}
static TAKEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// How many fingerprints of a worktree this process has taken (what a gate costs is that many readings of every file; the tests count them).
pub fn taken() -> usize { TAKEN.load(std::sync::atomic::Ordering::Relaxed) }
/// The fingerprint of the worktree now.
pub fn take(root: &Path, protected: &[String], run: &str) -> Res<Print> {
    TAKEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tree = of_value(&serde_json::to_value(tree_of(root, &own(run))?)?);
    Ok(Print { head: git_out(root, &["rev-parse", "HEAD"])?, tree, protected: protected_of(root, protected)? })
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
/// Written once: linked in, never renamed over, so of two writers at once the first stays and the other reads it.
fn write_once<T: Serialize + serde::de::DeserializeOwned>(r: &Ref, name: &str, v: T) -> Res<T> {
    let (file, tmp) = (r.dir().join(name), r.dir().join(format!(".{name}.{}", crate::util::random_hex(8))));
    write_json_durable(&tmp, &serde_json::to_value(&v)?)?;
    let _ = std::fs::hard_link(&tmp, &file);
    let _ = std::fs::remove_file(&tmp);
    Ok(read(r, name)?.unwrap_or(v))
}
/// The baseline of an attempt, taken before it runs: the first one written is the one that counts (a repeat reads it).
pub fn baseline(r: &Ref, take_now: impl FnOnce() -> Res<Print>) -> Res<Print> {
    if let Some(p) = read::<Print>(r, "baseline.json")? { return Ok(p); }
    write_once(r, "baseline.json", take_now()?)
}
pub fn baseline_of(r: &Ref) -> Res<Option<Print>> { read(r, "baseline.json") }
/// The approval, written once: a second `seal` of the same attempt reads the first.
pub fn seal(r: &Ref, a: Approval) -> Res<Approval> {
    if let Some(old) = read::<Approval>(r, "approval.json")? { return Ok(old); }
    write_once(r, "approval.json", a)
}
pub fn approval_of(r: &Ref) -> Res<Option<Approval>> { read(r, "approval.json") }
