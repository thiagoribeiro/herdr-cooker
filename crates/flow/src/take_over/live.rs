//! What taking over an older install does to this machine beyond files: an older version's processes (its keeper, its
//! page server with the web UI's front door) stopped and this version's started in their place, its plugin switched
//! off in herdr, and herdr's config written through herdr's own check. The tests put a stand-in in its place
//! (take_over.rs: `Sys`).
use super::Sys;
use crate::json::*;
use crate::store::files::read_json;
use crate::store::procid::{life, signal_marker, Life};
use std::path::Path;

pub struct Live;
/// The program a process runs is the older one's (its file is named `old…`), and not this very program: only those
/// are stopped.
fn old_program(pid: i64, old: &str) -> bool {
    let Ok(o) = std::process::Command::new("ps").args(["-p", &pid.to_string(), "-o", "args="]).output() else { return false };
    let args = String::from_utf8_lossy(&o.stdout);
    let prog = args.split_whitespace().next().unwrap_or("");
    let this = std::fs::canonicalize(crate::store::files::bin()).ok();
    Path::new(prog).file_name().map(|n| n.to_string_lossy().starts_with(old)).unwrap_or(false) && std::fs::canonicalize(prog).ok() != this
}
fn stop(m: &Value) {
    signal_marker(m, libc::SIGTERM, false);
    for n in 0..60 { if life(m) == Life::Gone { return; } if n == 40 { signal_marker(m, libc::SIGKILL, false); } crate::clock::sleep_ms(50); }
}
impl Sys for Live {
    fn launcher(&self) -> Option<String> { std::fs::read_to_string(crate::flow::send::shim()).ok() }
    fn stop_old(&self, data: &Path, old: &str) -> Vec<String> {
        let mut stopped: Vec<(i64, &str)> = vec![];
        for (file, what) in [("keeper.json", "keeper"), ("serve.json", "page server"), ("front-door.json", "page server")] {
            let Some(v) = read_json(&data.join(file)) else { continue };
            let pid = v.i("pid");
            if pid <= 1 || stopped.iter().any(|(p, _)| *p == pid) || life(&v) != Life::Alive || !old_program(pid, old) { continue; }
            stop(&v);
            stopped.push((pid, what));
        }
        let mut said: Vec<String> = stopped.into_iter().map(|(_, w)| w.to_string()).collect();
        said.dedup();
        said
    }
    fn start_new(&self, stopped: &[String]) {
        crate::keeper::ensure_keeper();
        if stopped.iter().any(|s| s == "page server") { crate::review_page::ensure_server(); }
        crate::webui::keep::ensure_door();
        crate::extras::sync_skill();
    }
    fn write_config(&self, file: &Path, next: &str) -> Result<(), String> { crate::extras::config::rewrite(file, next) }
    fn new_plugin_installed(&self) -> bool { crate::brand::installed_ids().map(|ids| ids.iter().any(|i| i == crate::brand::NAME)).unwrap_or(false) }
    /// An older plugin (herdr-superwork's, herdr-board's), when herdr still has it on: switched off (not removed), so its
    /// hooks no longer run the old program on the moved board. Never by itself.
    fn old_plugin_off(&self, old: &str) -> Option<bool> {
        if std::env::var("HERDR_PLUGIN_ID").as_deref() == Ok(old) { return None; }
        let run = |a: &[&str]| crate::herdr::cli::launch(None, &a.iter().map(|s| s.to_string()).collect::<Vec<_>>(), "", 15000).ok();
        let list = run(&["plugin", "list"])?;
        let on = list.stdout.lines().any(|l| l.trim_start().starts_with(&format!("- {old} (")) && l.contains(" enabled"));
        if !on { return Some(false); }
        run(&["plugin", "disable", old]).filter(|r| r.status == 0).map(|_| true)
    }
}
