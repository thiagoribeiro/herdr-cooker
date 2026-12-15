//! Who a process is, and whether it may be signalled: its start (Linux: boot id and start tick from /proc; macOS: start
//! time to the microsecond from `proc_pidinfo`), whether it is a zombie, and its process group; a marker's answer as
//! alive, gone or unknown; and the one way a marker's process is signalled, only once it is seen to be the same one.
use crate::clock::now;
use crate::json::*;
use serde_json::{json, Value};

/// What the system says of a process.
pub struct Info { pub start: String, pub zombie: bool, pub pgid: i32 }
/// `None`: no such process. `Denied`: it exists but cannot be looked at (another user's, no permission).
pub enum Seen { Info(Info), None, Denied }
/// `Unknown`: not enough evidence either way, so it is neither signalled nor taken for gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Life { Alive, Gone, Unknown }

/// Only a start of this form names a process for certain (`l1:<boot id>:<tick>`, `m1:<seconds>.<microseconds>`): a bare number
/// (an older Linux marker: no boot, so a pid reused after a reboot looks the same), an empty one or another platform's is not.
fn kind(start: &str) -> Option<&str> { start.split_once(':').map(|k| k.0).filter(|k| *k == "l1" || *k == "m1") }

/// No native answer: the process is there but unseen (`Denied`) or not there.
fn probe(pid: i64) -> Seen { if super::files::pid_alive(pid) { Seen::Denied } else { Seen::None } }
#[cfg(target_os = "macos")]
fn native(pid: i64) -> Option<Info> {
    let mut b: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    let got = unsafe { libc::proc_pidinfo(pid as libc::c_int, libc::PROC_PIDTBSDINFO, 0, &mut b as *mut _ as *mut libc::c_void, size) };
    (got == size).then(|| Info { start: format!("m1:{}.{:06}", b.pbi_start_tvsec, b.pbi_start_tvusec), zombie: b.pbi_status == libc::SZOMB, pgid: b.pbi_pgid as i32 }).or_else(|| zombie_by_ps(pid))
}
/// `proc_pidinfo` says nothing of a zombie (the process ended and waits for its parent to read it): `ps` does. It names no
/// start or group, and a zombie is never signalled.
#[cfg(target_os = "macos")]
fn zombie_by_ps(pid: i64) -> Option<Info> {
    if !super::files::pid_alive(pid) { return None; }
    let out = std::process::Command::new("ps").args(["-o", "stat=", "-p", &pid.to_string()]).output().ok()?;
    String::from_utf8_lossy(&out.stdout).trim_start().starts_with('Z').then(|| Info { start: String::new(), zombie: true, pgid: 0 })
}
#[cfg(not(target_os = "macos"))]
fn native(pid: i64) -> Option<Info> {
    static BOOT: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    let boot = BOOT.get_or_init(|| std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok().map(|s| s.trim().to_string())).as_ref()?;
    let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let mut f = s[s.rfind(')')? + 2..].split(' '); // state, ppid, pgrp, …, starttime at 19
    let (state, pgid, tick) = (f.next()?, f.nth(1)?, f.nth(16)?);
    Some(Info { start: format!("l1:{boot}:{tick}"), zombie: state.starts_with('Z'), pgid: pgid.parse().ok()? })
}
pub fn inspect(pid: i64) -> Seen {
    if pid <= 0 { return Seen::None; }
    native(pid).map_or_else(|| probe(pid), Seen::Info)
}
/// The start that names a process, where the system tells.
pub fn proc_start(pid: i64) -> Option<String> { match inspect(pid) { Seen::Info(i) => Some(i.start), _ => None } }
/// `{pid, start, started}` of a process: its marker.
pub fn marker_of(pid: i64) -> Obj { obj(json!({ "pid": pid, "start": proc_start(pid), "started": now() })) }

/// What a marker's process is, given what the system says of its pid.
pub fn judge(m: &Value, seen: &Seen) -> Life {
    let start = m.s("start");
    match seen {
        _ if m.i("pid") <= 0 => Life::Gone,
        Seen::None => Life::Gone,
        Seen::Denied => Life::Unknown,
        Seen::Info(i) if i.zombie => Life::Gone, // it holds the number and runs nothing: the marked process is not running
        Seen::Info(i) => match (kind(start), kind(&i.start)) {
            (Some(a), Some(b)) if a == b => if start == i.start { Life::Alive } else { Life::Gone }, // another boot or another process
            // An older Linux marker (the tick alone): a different tick is another process; the same tick proves nothing of the boot.
            (None, Some("l1")) if !start.is_empty() && start.bytes().all(|b| b.is_ascii_digit()) && i.start.rsplit(':').next() != Some(start) => Life::Gone,
            _ => Life::Unknown,
        },
    }
}
pub fn life(m: &Value) -> Life { judge(m, &inspect(m.i("pid"))) }
/// Is the marker's process still there, as far as anyone can tell? Unknown counts: nothing is restarted or cleaned up on it.
pub fn marker_alive(m: &Value) -> bool { life(m) != Life::Gone }
/// Signal the marker's process (its whole group when `group` and it leads its own), only once it is seen to be that
/// process: never an unknown or foreign one, never this one, never a group it does not lead.
pub fn signal_marker(m: &Value, sig: i32, group: bool) -> bool {
    let pid = m.i("pid");
    let seen = inspect(pid);
    if pid <= 1 || pid == std::process::id() as i64 || judge(m, &seen) != Life::Alive { return false; }
    let leads = matches!(&seen, Seen::Info(i) if i.pgid as i64 == pid);
    unsafe { libc::kill(if group && leads { -(pid as libc::pid_t) } else { pid as libc::pid_t }, sig) == 0 }
}
