//! What a step's work leaves running, from what is tied to it and nothing else: its panes (found by the launch's token, window.rs)
//! with the tree herdr says runs in them, every process of this user that carries the token in its environment (a child that
//! left its terminal keeps it), and, only to be named and never signalled, what runs from the unit's worktree, the step's folders
//! or holds a file open there. Ending is for what is tied (herdr's tree, the token), once its start still names the process
//! (a reused pid is never signalled). What cannot be read is a `gap`: nothing is then proved. Linux reads `/proc`; elsewhere the
//! token census cannot be made and there is always a gap.
use super::{mark, window};
use crate::herdr::launched::tree;
use crate::herdr::procs::signal;
use crate::json::*;
use crate::leftovers::ends::{folders, found_where, Ended};
use crate::leftovers::procs::{in_folder, own_line, runs_under, this_program};
use crate::store::procid::{marker_alive, proc_start};
use crate::store::tasks::Task;

#[derive(Default, Debug)]
pub struct Census {
    /// The step's own panes (they carry its token) that are still there.
    pub panes: Vec<String>,
    /// Tied to the step (herdr's tree, its token): pid and start, the agent and its shell and helpers left out.
    pub tied: Vec<(i64, String)>,
    /// Running from its folders or holding a file there with no tie: named for a person, never signalled.
    pub strays: Vec<String>,
    /// What could not be read or is not at rest: the step's work is not proved ended while there is one.
    pub gaps: Vec<String>,
}
impl Census { pub fn clear(&self) -> bool { self.tied.is_empty() && self.strays.is_empty() && self.gaps.is_empty() } }

/// Processes of this user whose open files or working folder are under `dir` (Linux).
fn holding(dir: &std::path::Path) -> Vec<i32> {
    let (dir, mut out) = (std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf()), vec![]);
    for e in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<i32>().ok()) else { continue };
        if std::fs::read_dir(e.path().join("fd")).into_iter().flatten().flatten().any(|f| std::fs::read_link(f.path()).is_ok_and(|l| l.starts_with(&dir))) { out.push(pid); }
    }
    out
}
/// Processes of this user with `token` in their environment (Linux).
fn carrying(token: &str) -> Vec<i32> {
    std::fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str()?.parse::<i32>().ok())
        .filter(|p| crate::herdr::procs::environ(*p as i64, window::ENV) == Some(Some(token.to_string()))).collect()
}
pub fn scan(t: &Task) -> Census {
    let (mut c, api) = (Census::default(), crate::flow::task::h(t));
    let Some(m) = mark::of(t) else { c.gaps.push("not a step's row".into()); return c };
    let ws = [t.at("paneIntent").s("workspace"), t.at("link").s("workspace")].into_iter().find(|w| !w.is_empty()).unwrap_or("");
    let (mut own, mut shells, mut launched) = (own_line(), vec![], vec![]);
    let listed = if ws.is_empty() { Ok(vec![]) } else { api.panes(Some(ws)) };
    match listed {
        Err(e) if e.code == "workspace_not_found" => {} // its space is closed: it has no pane
        Err(e) => c.gaps.push(format!("herdr does not list its space: {}", e.message)),
        Ok(panes) => for p in panes {
            let id = p.t("pane_id");
            let shell = api.shell_pid(&id).map(|s| s as i32);
            shells.extend(shell);
            match api.pane_env(&id, window::ENV) {
                Some(Some(v)) if v == m.claim => {}
                Some(_) => continue, // another's pane (yours, another step's): its shell is only kept out of the strays
                None => { c.gaps.push(format!("pane {id}: its environment cannot be read")); continue; }
            }
            c.panes.push(id.clone());
            match tree(&api, &id, t.s("agent")) {
                Some(tr) => { own.extend(tr.own.iter().map(|p| *p as i32)); launched.extend(tr.launched.iter().map(|p| *p as i32)); }
                None => c.gaps.push(format!("herdr does not say what runs in pane {id}")),
            }
            match api.agent_get(&id) { Ok(Some(a)) if ["working", "unknown"].contains(&a.s("agent_status")) => c.gaps.push(format!("the agent in pane {id} is {}", a.s("agent_status"))), Err(e) => c.gaps.push(format!("agent of pane {id}: {}", e.message)), _ => {} }
        },
    }
    if cfg!(target_os = "linux") { launched.extend(carrying(&m.claim)); } else { c.gaps.push("its token cannot be looked for here (needs /proc)".into()); }
    launched.retain(|p| !own.contains(p) && !this_program(*p));
    launched.sort(); launched.dedup();
    c.tied = launched.iter().map(|p| (*p as i64, proc_start(*p as i64).unwrap_or_default())).collect();
    let (mut seen, held) = (vec![], folders(t));
    for p in held.iter().flat_map(|d| in_folder(d).into_iter().chain(if cfg!(target_os = "linux") { holding(d) } else { vec![] })) {
        if own.contains(&p) || launched.contains(&p) || seen.contains(&p) || this_program(p) || runs_under(p, &shells) { continue; }
        seen.push(p); c.strays.push(found_where(p));
    }
    c
}
/// Ends what is tied to the step, asked and then forced, each only while its start still names it; what would not end and what
/// has no tie are named.
pub fn end_tied(t: &Task) -> Ended { end_census(&scan(t)) }
pub fn end_census(c: &Census) -> Ended {
    let mut out = Ended::default();
    let marker = |(p, s): &(i64, String)| json!({ "pid": p, "start": s });
    for sig in [libc::SIGTERM, libc::SIGKILL] {
        for m in c.tied.iter().map(marker).filter(marker_alive) { signal(&m, sig); }
        let until = crate::clock::now() + 3000;
        while c.tied.iter().map(marker).any(|m| marker_alive(&m)) && crate::clock::now() < until { crate::clock::pause(100); }
    }
    for p in &c.tied { let w = crate::herdr::busy::found(p.0); if marker_alive(&marker(p)) { out.left.push(format!("{w}, which would not end")); } else { out.ended.push(w); } }
    out.left.extend(c.strays.iter().cloned());
    out
}
/// A finished step's own pane is closed, and only that: the pane that carries the step's token (read again now), with its agent
/// at rest and nothing tied to the step or holding its folders. Anything else, or any doubt, leaves it open. A pane that is
/// not the step's (the unit's root pane, one a person opened) has no token and is never closed.
pub fn close_own(t: &Task) {
    let c = scan(t);
    if !c.clear() { return; }
    let (api, claim) = (crate::flow::task::h(t), mark::of(t).map(|m| m.claim).unwrap_or_default());
    for p in &c.panes { if api.pane_env(p, window::ENV) == Some(Some(claim.clone())) { api.pane_close(p); } }
}
