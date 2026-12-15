//! Writing a file whole or not at all (with the sync a critical file needs), reading one as missing, valid or corrupt,
//! and keeping what could not be read as evidence. What each outcome means: docs/state-files.md.
use crate::err::{Error, Res};
use crate::json::*;
use std::cell::Cell;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The steps of a write, in order. The rename is the commit: a failure before it leaves the old file as it was, one
/// after it (SyncDir) leaves the new file in place, with its durability unconfirmed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase { Create, Write, SyncFile, Rename, SyncDir }
thread_local! { static FAIL: Cell<Option<(Phase, u32)>> = const { Cell::new(None) }; }
/// What tests use: every write of this thread fails at this step until it is called with None.
pub fn inject(p: Option<Phase>) { FAIL.with(|f| f.set(p.map(|p| (p, 0)))); }
/// Tests: the same, but the first `skip` times that step is reached it passes, so a later write of the same operation fails.
pub fn inject_nth(p: Phase, skip: u32) { FAIL.with(|f| f.set(Some((p, skip)))); }
fn at(p: Phase) -> io::Result<()> {
    FAIL.with(|f| match f.get() {
        Some((q, 0)) if q == p => Err(io::Error::other(format!("injected failure at {p:?}"))),
        Some((q, n)) if q == p => { f.set(Some((q, n - 1))); Ok(()) }
        _ => Ok(()),
    })
}

/// Whether a failed full sync only says the file system has none (then a plain sync is all there is). Any other error
/// is a real failure of the disk and is never covered up.
pub fn unsupported(errno: Option<i32>) -> bool { errno.is_some_and(|e| [libc::ENOTSUP, libc::ENOTTY, libc::EINVAL].contains(&e)) }
#[cfg(target_os = "macos")]
fn full_sync(f: &File) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    if unsafe { libc::fcntl(f.as_raw_fd(), libc::F_FULLFSYNC) } != -1 { return Ok(()); }
    let e = io::Error::last_os_error();
    if unsupported(e.raw_os_error()) { f.sync_all() } else { Err(e) }
}
#[cfg(not(target_os = "macos"))]
fn full_sync(f: &File) -> io::Result<()> { f.sync_all() }

fn name_of(file: &Path) -> String { file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() }
/// A name no other write has, in this process or another: written with `create_new`.
fn temp_in(dir: &Path, label: &str) -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    dir.join(format!(".{label}.{}.{}.tmp", std::process::id(), N.fetch_add(1, Ordering::Relaxed)))
}
fn stage<T>(tmp: &Path, durable: bool, fill: impl FnOnce(&mut File) -> io::Result<T>) -> io::Result<T> {
    at(Phase::Create)?;
    let mut f = OpenOptions::new().write(true).create_new(true).open(tmp)?;
    at(Phase::Write)?;
    let made = fill(&mut f)?;
    if durable { at(Phase::SyncFile)?; full_sync(&f)?; }
    at(Phase::Rename)?;
    Ok(made)
}
/// Written whole or not at all: a temporary file of its own, then renamed over it. `durable`: the file is synced before
/// the rename and its folder after it. A failure before the rename is an error with the old file untouched; one of the
/// folder's sync is an error too, but the new file is in place (committed, not confirmed on disk): do not repeat what
/// it records.
pub fn put(file: &Path, bytes: &[u8], durable: bool) -> Res<()> {
    let (dir, name) = (file.parent().unwrap_or(Path::new("")), name_of(file));
    put_with(dir, &name, durable, |f| f.write_all(bytes), |_| name.clone()).map(|_| ())
}
/// The same for a file that is streamed: `fill` writes it (and may hash it on the way, so it is never read whole), and
/// `name_of` names it in `dir` from what `fill` returned (a content address). `label` names the temporary file. Returns
/// the file's path and what `fill` returned. The phases, failures and `inject` are those of `put`.
pub fn put_with<T>(dir: &Path, label: &str, durable: bool, fill: impl FnOnce(&mut File) -> io::Result<T>, name_of: impl FnOnce(&T) -> String) -> Res<(PathBuf, T)> {
    if !dir.as_os_str().is_empty() { fs::create_dir_all(dir)?; }
    let tmp = temp_in(dir, label);
    let done = stage(&tmp, durable, fill).and_then(|made| { let file = dir.join(name_of(&made)); fs::rename(&tmp, &file).map(|_| (file, made)) });
    let (file, made) = match done { Ok(d) => d, Err(e) => { let _ = fs::remove_file(&tmp); return Err(e.into()); } };
    if durable {
        let synced = if dir.as_os_str().is_empty() { Path::new(".") } else { dir };
        at(Phase::SyncDir).and_then(|_| File::open(synced)?.sync_all())
            .map_err(|e| Error::new(format!("{} was written, but not confirmed on disk: {e}", file.display())))?;
    }
    Ok((file, made))
}

/// What could not be read, kept beside the file as `<file>.corrupt-<hash of the bytes>`: a copy of its own, read-only,
/// made once (the same bytes again are found there). The program never reads or writes it.
pub fn keep_evidence(file: &Path, bytes: &[u8]) {
    if bytes.iter().all(|b| b.is_ascii_whitespace()) { return; }
    let sum = bytes.iter().fold(0xcbf29ce484222325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3));
    let kept = file.with_file_name(format!("{}.corrupt-{sum:016x}", name_of(file)));
    if kept.exists() || put(&kept, bytes, false).is_err() { return; }
    let _ = fs::set_permissions(&kept, fs::Permissions::from_mode(0o400));
}
/// A JSON file with the bytes it was read from: Ok(None) when it is missing, an error when it cannot be read or is not
/// JSON (its bytes are kept as evidence).
fn load(file: &Path) -> Res<Option<(Value, Vec<u8>)>> {
    let bytes = match fs::read(file) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(Error::new(format!("{} cannot be read: {e}", file.display()))),
    };
    match serde_json::from_slice(&bytes) { Ok(v) => Ok(Some((v, bytes))), Err(e) => Err(corrupt(file, &bytes, &e.to_string())) }
}
/// A JSON file: Ok(None) when it is missing, Ok(Some) when valid, an error when it cannot be read or is not JSON.
pub fn load_json(file: &Path) -> Res<Option<Value>> { Ok(load(file)?.map(|(v, _)| v)) }
/// The same for a file that holds one JSON object: anything else is corrupt.
pub fn load_obj(file: &Path) -> Res<Option<Obj>> {
    match load(file)? {
        None => Ok(None),
        Some((Value::Object(o), _)) => Ok(Some(o)),
        Some((_, bytes)) => Err(corrupt(file, &bytes, "not a JSON object")),
    }
}
fn corrupt(file: &Path, bytes: &[u8], why: &str) -> Error {
    keep_evidence(file, bytes);
    Error::new(format!("{} is corrupt ({why}); its content was kept beside it as .corrupt-… and nothing was changed", file.display()))
}
/// The next number of a counter file (a task's `seq`): a missing file starts at 1, a corrupt one is an error, so a
/// number is never given twice.
pub fn bump(file: &Path) -> Res<i64> {
    let n = match load(file)? {
        None => 0,
        Some((v, _)) if v.is_u64() => v.as_u64().unwrap_or(0) as i64,
        Some((_, bytes)) => return Err(corrupt(file, &bytes, "not a number")),
    } + 1;
    put(file, n.to_string().as_bytes(), true)?;
    Ok(n)
}
