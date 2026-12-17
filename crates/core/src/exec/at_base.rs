//! Are a policy's protected paths exactly what a commit holds? `disk` is what `seal::protected_of` read of them (names and modes); the bytes
//! of every file are hashed again the way `git add` would (the repository's own eol and filter rules, so a clean checkout is the same, or the bytes of the base's own blob; never `git status` or its stat cache) and set beside the commit's own tree: a file edited, added,
//! removed or made a link, or a changed exec bit, is a difference. It is the one reference that does not move: the run's base commit.
use crate::err::Res;
use crate::store::repos::{git_cmd, git_out};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::process::Stdio;

/// What `commit` holds under the protected paths: path → (git mode, object id).
fn held(root: &Path, protected: &[String], commit: &str) -> Res<BTreeMap<String, (String, String)>> {
    let out = git_cmd().args(["ls-tree", "-r", "-z", commit, "--"]).args(protected).current_dir(root).stdin(Stdio::null()).output()?;
    if !out.status.success() { crate::fail!("git ls-tree {commit}: {}", String::from_utf8_lossy(&out.stderr).trim()); }
    let mut m = BTreeMap::new();
    for e in out.stdout.split(|b| *b == 0).filter(|e| !e.is_empty()) {
        let e = String::from_utf8_lossy(e);
        let (meta, path) = e.split_once('\t').ok_or_else(|| crate::err::Error::new("git ls-tree: an entry with no path"))?;
        let mut f = meta.split(' ');
        let (mode, _, id) = (f.next().unwrap_or(""), f.next(), f.next().unwrap_or(""));
        m.insert(path.to_string(), (mode.to_string(), id.to_string()));
    }
    Ok(m)
}
/// The object ids git would give these files, read from the disk in one `git hash-object`.
fn ids(root: &Path, files: &[&str], filters: bool) -> Res<Vec<String>> {
    if files.is_empty() { return Ok(vec![]); }
    if files.iter().any(|f| f.contains('\n')) { crate::refuse!("a protected file has a newline in its name"); }
    let mut c = git_cmd();
    c.args(["hash-object"]).args(if filters { None } else { Some("--no-filters") }).arg("--stdin-paths").current_dir(root).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn()?;
    let mut stdin = child.stdin.take().expect("piped");
    let out = std::thread::scope(|s| { s.spawn(move || { let _ = stdin.write_all(files.join("\n").as_bytes()); }); child.wait_with_output() })?;
    if !out.status.success() { crate::fail!("git hash-object: {}", String::from_utf8_lossy(&out.stderr).trim()); }
    Ok(String::from_utf8_lossy(&out.stdout).lines().map(String::from).collect())
}
/// Each file's id as `git add` gives it; one whose id is not the base's is hashed again as its raw bytes, which are the base's when git keeps
/// a blob committed with CRLF as it is (`core.autocrlf` over such a blob: `hash-object` has no index to tell it so).
fn ids_of(root: &Path, files: &[&str], base: &BTreeMap<String, (String, String)>) -> Res<Vec<String>> {
    let mut got = ids(root, files, true)?;
    if got.len() != files.len() { crate::fail!("git hash-object answered for {} of {} protected files", got.len(), files.len()); }
    let off: Vec<usize> = (0..files.len()).filter(|i| base.get(files[*i]).map(|(_, id)| id) != Some(&got[*i])).collect();
    let raw = ids(root, &off.iter().map(|i| files[*i]).collect::<Vec<_>>(), false)?;
    for (i, id) in off.into_iter().zip(raw) { if base.get(files[i]).map(|(_, b)| b) == Some(&id) { got[i] = id; } }
    Ok(got)
}
/// Why the protected paths are not what `commit` holds, in a few words; None when they are the same. An error when it cannot be told.
pub fn differs(root: &Path, protected: &[String], disk: &BTreeMap<String, String>, commit: &str) -> Res<Option<String>> {
    let base = held(root, protected, commit)?;
    let files: Vec<&str> = disk.iter().filter(|(_, e)| e.starts_with("file:")).map(|(k, _)| k.as_str()).collect();
    let mut found = ids_of(root, &files, &base)?.into_iter();
    let mut now: BTreeMap<&str, (String, String)> = BTreeMap::new();
    for (k, e) in disk {
        if let Some(rest) = e.strip_prefix("file:") {
            let mode = u32::from_str_radix(rest.split(':').next().unwrap_or(""), 8).unwrap_or(0);
            now.insert(k, (if mode & 0o100 != 0 { "100755" } else { "100644" }.into(), found.next().unwrap_or_default()));
        } else if let Some(target) = e.strip_prefix("link:") {
            // a link is held as a blob of its target; compare the target itself
            let id = base.get(k).filter(|(m, _)| m == "120000").map(|(_, id)| id.clone()).unwrap_or_default();
            let same = !id.is_empty() && git_out(root, &["cat-file", "blob", &id]).is_ok_and(|t| t == target);
            now.insert(k, ("120000".into(), if same { id } else { String::new() }));
        }
    }
    let wrong = now.iter().find(|(k, v)| base.get(**k) != Some(v)).map(|(k, _)| k.to_string()).or_else(|| base.keys().find(|k| !now.contains_key(k.as_str())).cloned());
    Ok(wrong.map(|k| format!("protected file `{k}` is not what the base commit has")))
}
