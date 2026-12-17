//! Processes that run from a folder (a dev server a task's agent or reviewer started in its temporary folder), and
//! stopping them before the folder goes, as stopping a task ends its panes: this user's own processes only, never this
//! one or one it runs under. A process runs from a folder when its working folder or its program is in it (Linux:
//! /proc; elsewhere `lsof`).
use crate::store::procid::{inspect, Seen};
use std::{fs, io};
use std::path::{Path, PathBuf};

fn inside(p: &Path, dir: &Path) -> bool { p.starts_with(dir) }
/// The process a process runs under.
fn parent_of(pid: i32) -> Option<i32> {
    #[cfg(target_os = "linux")] { std::fs::read_to_string(format!("/proc/{pid}/stat")).ok().and_then(|s| s.rfind(')').and_then(|i| s[i + 2..].split(' ').nth(1).and_then(|x| x.parse::<i32>().ok()))) }
    #[cfg(not(target_os = "linux"))] { std::process::Command::new("ps").args(["-o", "ppid=", "-p", &pid.to_string()]).output().ok().and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse().ok()) }
}
/// A process and the ones it runs under, up to the first.
fn line_of(pid: i32) -> Vec<i32> {
    let mut v = vec![pid];
    for _ in 0..64 { match parent_of(*v.last().unwrap()) { Some(up) if up > 1 && !v.contains(&up) => v.push(up), _ => break } }
    v
}
/// This process and the ones it runs under.
pub fn own_line() -> Vec<i32> {
    let me = std::process::id() as i32;
    let mut line = line_of(me);
    // Simulated process ids belong to the fake's namespace, not a sandbox's real ancestors (often pid 2).
    if let Some(fake) = crate::herdr::cli::fake() { line.retain(|p| *p == me || fake.alive(*p as i64).is_none()); }
    line
}
/// A process that is gone, or a zombie that only waits for its parent to read it.
fn ended(pid: i32) -> bool { !crate::herdr::procs::running(pid as i64) }
/// Process directories may be owned by root when a process is non-dumpable. For proof, read the real and effective UIDs.
fn owned(entry: &fs::DirEntry, uid: u32, proof: bool) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    if !proof { return Ok(entry.metadata()?.uid() == uid); }
    let status = fs::read(entry.path().join("status"))?;
    let line = status.split(|&b| b == b'\n').find_map(|line| line.strip_prefix(b"Uid:"));
    let mut uids = line.and_then(|line| std::str::from_utf8(line).ok()).unwrap_or("").split_whitespace().map(str::parse::<u32>);
    match (uids.next(), uids.next()) {
        (Some(Ok(real)), Some(Ok(effective))) => Ok(real == uid || effective == uid),
        _ => Err(io::Error::new(io::ErrorKind::InvalidData, "missing process UIDs")),
    }
}
/// The shared /proc walk. Its errors are retained for callers that need proof.
fn mine(exclude: Vec<i32>, proof: bool) -> io::Result<impl Iterator<Item = io::Result<(i32, PathBuf)>>> {
    let dirs = cfg!(target_os = "linux").then(|| fs::read_dir("/proc")).transpose()?;
    let uid = crate::agents::scratch::uid();
    Ok(dirs.into_iter().flatten().filter_map(move |entry| {
        let entry = match entry { Ok(e) => e, Err(e) => return Some(Err(e)) };
        let pid = entry.file_name().to_str()?.parse::<i32>().ok()?;
        if exclude.contains(&pid) { return None; }
        match owned(&entry, uid, proof) {
            Ok(true) => Some(Ok((pid, entry.path()))),
            Ok(false) => None,
            Err(_) if ended(pid) => None,
            Err(e) => Some(Err(io::Error::new(e.kind(), format!("cannot read PID {pid} ownership: {e}")))),
        }
    }))
}
#[cfg(target_os = "linux")]
fn running_from(dir: &Path) -> Vec<i32> {
    let link = |at: &Path, w: &str| std::fs::read_link(at.join(w)).ok().map(|p| PathBuf::from(p.display().to_string().trim_end_matches(" (deleted)")));
    mine(vec![], false).into_iter().flatten().flatten().filter(|(_, at)| link(at, "cwd").map(|p| inside(&p, dir)).unwrap_or(false) || link(at, "exe").map(|p| inside(&p, dir)).unwrap_or(false)).map(|(p, _)| p).collect()
}
#[cfg(not(target_os = "linux"))]
fn running_from(dir: &Path) -> Vec<i32> {
    let uid = crate::agents::scratch::uid().to_string();
    let Ok(o) = std::process::Command::new("lsof").args(["-a", "-u", &uid, "-d", "cwd,txt", "-Fpn"]).stderr(std::process::Stdio::null()).output() else { return vec![] };
    let (mut out, mut pid) = (vec![], 0);
    for l in String::from_utf8_lossy(&o.stdout).lines() {
        if let Some(p) = l.strip_prefix('p') { pid = p.parse().unwrap_or(0); }
        else if let Some(n) = l.strip_prefix('n') { if pid > 0 && inside(Path::new(n), dir) && !out.contains(&pid) { out.push(pid); } }
    }
    out
}
/// What runs from the folder now, this process and the ones it runs under left out.
pub fn in_folder(dir: &Path) -> Vec<i32> {
    let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let own = own_line();
    running_from(&dir).into_iter().filter(|p| !own.contains(p)).collect()
}
/// What runs from the folder that does not run under `under` (a pane's shell: the task's own agent, at rest there).
pub fn in_folder_but(dir: &Path, under: Option<i32>) -> Vec<i32> {
    in_folder(dir).into_iter().filter(|p| under.map(|u| !line_of(*p).contains(&u)).unwrap_or(true)).collect()
}
/// Stop what runs from the folder: asked to end, then, a few seconds on, ended. How many there were.
pub fn stop_in(dir: &Path) -> usize {
    if std::fs::symlink_metadata(dir).map(|m| m.file_type().is_symlink()).unwrap_or(true) { return 0; } // never through a link
    let pids = in_folder(dir);
    end(&pids);
    pids.len()
}
/// End processes: asked to end, then, a few seconds on, ended. Those that still run.
pub fn end(pids: &[i32]) -> Vec<i32> {
    let seen: Vec<_> = pids.iter().map(|p| (*p, crate::store::procid::proc_start(*p as i64))).collect(); // who they are, before the first signal
    end_seen(&seen)
}
/// The same for processes seen earlier (pid and start): each is signalled only while its start still names it, and one whose pid
/// is another process now counts as ended.
pub fn end_seen(seen: &[(i32, Option<String>)]) -> Vec<i32> {
    let mark = |(p, s): &(i32, Option<String>)| serde_json::json!({ "pid": p, "start": s });
    let gone = |m: &(i32, Option<String>)| !crate::herdr::procs::named_running(&mark(m));
    for sig in [libc::SIGTERM, libc::SIGKILL] {
        let left: Vec<_> = seen.iter().filter(|m| !gone(m)).collect();
        if left.is_empty() { break; }
        for m in &left { crate::herdr::procs::signal(&mark(m), sig); }
        for _ in 0..30 { if left.iter().all(|m| gone(m)) { break; } std::thread::sleep(std::time::Duration::from_millis(100)); }
    }
    seen.iter().filter(|m| !gone(m)).map(|m| m.0).collect()
}
/// Best-effort token lookup used by pane cleanup and searches for task processes.
pub fn with_env(key: &str, is: impl Fn(&str) -> bool) -> Vec<i32> {
    env_matches(key, is, false).unwrap_or_default().into_iter().map(|(pid, _)| pid).collect()
}
/// A check needs proof across the whole token census before it can be retried.
pub fn with_env_checked(key: &str, token: &str) -> Result<Vec<(i32, Option<String>)>, String> {
    if !cfg!(target_os = "linux") { return Err("its token cannot be looked for here (needs /proc)".into()); }
    env_matches(key, |value| value == token, true).map_err(|why| format!("incomplete /proc census: {why}"))
}
fn live_start(pid: i32) -> Result<Option<String>, String> {
    match inspect(pid.into()) {
        Seen::None | Seen::Info(crate::store::procid::Info { zombie: true, .. }) => Ok(None),
        Seen::Info(info) => Ok(Some(info.start)),
        Seen::Denied => Err(format!("cannot identify PID {pid}")),
    }
}
fn env_matches(key: &str, is: impl Fn(&str) -> bool, proof: bool) -> Result<Vec<(i32, Option<String>)>, String> {
    let mut tied = vec![];
    for entry in mine(own_line(), proof).map_err(|e| e.to_string())? {
        let (pid, _) = match entry {
            Ok(p) => p,
            Err(e) if proof => return Err(e.to_string()),
            Err(_) => continue,
        };
        let start = if proof {
            let Some(start) = live_start(pid)? else { continue };
            Some(start)
        } else {
            if ended(pid) || this_program(pid) { continue; }
            None
        };
        let env = crate::herdr::procs::environ(pid.into(), key);
        if let Some(start) = &start {
            let Some(now) = live_start(pid)? else { continue };
            if &now != start { return Err(format!("identity of PID {pid} changed while reading its environment")); }
        }
        if matches_token(pid, env, &is, proof)? { tied.push((pid, start)); }
    }
    Ok(tied)
}
fn matches_token(pid: i32, env: Option<Option<String>>, is: impl Fn(&str) -> bool, proof: bool) -> Result<bool, String> {
    match env {
        Some(Some(value)) => Ok(is(&value)),
        None if proof => Err(format!("cannot read PID {pid} environment")),
        _ => Ok(false),
    }
}
#[cfg(test)]
mod census_tests {
    #[test]
    fn proof_distinguishes_an_unreadable_environment_from_an_absent_token() {
        let matches = |v: &str| v == "check";
        assert!(super::matches_token(1, None, matches, true).is_err());
        assert!(!super::matches_token(1, None, matches, false).unwrap());
        assert!(!super::matches_token(1, Some(None), matches, true).unwrap());
        assert!(super::matches_token(1, Some(Some("check".into())), matches, true).unwrap());
    }
}
/// This user's processes with a file open under `dir`, this program's own left out. Linux only.
pub fn holding(dir: &Path) -> Vec<i32> {
    let dir = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    mine(own_line(), false).into_iter().flatten().flatten().map(|(p, _)| p).filter(|p| crate::herdr::procs::links(*p as i64).iter().any(|l| Path::new(l).starts_with(&dir))).collect()
}
/// This user's processes started for a task, wherever they run now: their temporary folder (`TMPDIR`, which only a
/// task's agent and reviewers get, temp.rs) is in `tmp`. This program's own runs are left out. Linux only.
pub fn started_in(tmp: &Path) -> Vec<i32> {
    let real = std::fs::canonicalize(tmp).unwrap_or_else(|_| tmp.to_path_buf());
    with_env("TMPDIR", |d| inside(Path::new(d), tmp) || inside(Path::new(d), &real))
}
/// Does the process run this program (the board's own runs: a keeper, a task's runner)? Linux only.
pub fn this_program(pid: i32) -> bool {
    let exe = |p: &str| std::fs::read_link(p).ok();
    cfg!(target_os = "linux") && exe("/proc/self/exe").is_some() && exe(&format!("/proc/{pid}/exe")) == exe("/proc/self/exe")
}
/// Does the process run under one of `under` (the shells of a task's panes)?
pub fn runs_under(pid: i32, under: &[i32]) -> bool { line_of(pid).iter().any(|p| under.contains(p)) }
