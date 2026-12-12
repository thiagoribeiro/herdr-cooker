//! An older install's process, told by the program it runs: its marker was written before a start named a process for
//! certain, so the marker alone never lets it be signalled, and the older program it runs does, as before.
use crate::json::*;
use crate::store::procid::{life, marker_of, Life};
use serde_json::Value;
use std::path::Path;

/// Does the process run the older install's program (its file is named `old…`), and not this very program?
fn runs_old(pid: i64, old: &str) -> bool {
    let Some(args) = crate::herdr::procs::command(pid) else { return false };
    let prog = args.split_whitespace().next().unwrap_or("");
    let this = std::fs::canonicalize(crate::store::files::bin()).ok();
    Path::new(prog).file_name().is_some_and(|n| n.to_string_lossy().starts_with(old)) && std::fs::canonicalize(prog).ok() != this
}
/// What to signal for an older install's process `m`: the process as it is now, when `m` does not show it to be another
/// one and it runs the older program. None: leave it be.
pub fn signalable(m: &Value, old: &str) -> Option<Value> {
    let pid = m.i("pid");
    (life(m) != Life::Gone && runs_old(pid, old)).then(|| Value::Object(marker_of(pid)))
}
