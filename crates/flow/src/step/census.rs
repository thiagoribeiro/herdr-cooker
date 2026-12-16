//! What a step's work leaves running, from what is tied to it and nothing else: its panes (found by the launch's token, window.rs)
//! with the tree herdr says runs in them, every process of this user that carries the token in its environment (a child that
//! left its terminal keeps it), and, only to be named and never signalled, what runs from the unit's worktree, the step's folders
//! or holds a file open there. Ending is for what is tied (herdr's tree, the token), once its start still names the process
//! (a reused pid is never signalled). What cannot be read is a `gap`: nothing is then proved. Linux reads `/proc`; elsewhere the
//! token census cannot be made and there is always a gap.
use super::{mark, window};
use crate::herdr::launched::tree;
use crate::json::*;
use crate::leftovers::ends::{folders, found_where, Ended};
use crate::leftovers::procs::{end_seen, holding, in_folder, own_line, runs_under, this_program, with_env};
use crate::store::procid::proc_start;
use crate::store::tasks::Task;

#[derive(Default, Debug)]
pub struct Census {
    /// The step's own panes (they carry its token) that are still there.
    pub panes: Vec<String>,
    /// Tied to the step (herdr's tree, its token): pid and start, the agent and its shell and helpers left out.
    pub tied: Vec<(i32, Option<String>)>,
    /// Running from its folders or holding a file there with no tie: named for a person, never signalled.
    pub strays: Vec<String>,
    /// What could not be read or is not at rest: the step's work is not proved ended while there is one.
    pub gaps: Vec<String>,
}
impl Census { pub fn clear(&self) -> bool { self.tied.is_empty() && self.strays.is_empty() && self.gaps.is_empty() } }

pub fn scan(t: &Task) -> Census {
    let (mut c, api) = (Census::default(), crate::flow::task::h(t));
    let Some(m) = mark::of(t) else { c.gaps.push("not a step's row".into()); return c };
    let ws = [t.at("paneIntent").s("workspace"), t.at("link").s("workspace")].into_iter().find(|w| !w.is_empty()).unwrap_or("");
    let (mut own, mut shells, mut launched, mut blind) = (own_line(), vec![], vec![], false);
    match if ws.is_empty() { Ok(window::Panes::default()) } else { window::sort(&api, ws, &m.claim) } {
        Err(e) if e.code == "workspace_not_found" => {} // its space is closed: it has no pane
        Err(e) => { blind = true; c.gaps.push(format!("herdr does not list its space: {}", e.message)); }
        Ok(panes) => {
            shells.extend(panes.others.iter().chain(&panes.own).chain(&panes.unread).filter_map(|p| api.shell_pid(p.s("pane_id"))).map(|s| s as i32)); // kept out of the strays
            for p in &panes.unread { blind = true; c.gaps.push(format!("pane {}: its environment cannot be read", p.s("pane_id"))); }
            for p in &panes.own {
                let id = p.s("pane_id");
                c.panes.push(id.into());
                match tree(&api, id, t.s("agent")) {
                    Some(tr) => { own.extend(tr.own.iter().map(|p| *p as i32)); launched.extend(tr.launched.iter().map(|p| *p as i32)); }
                    None => { blind = true; c.gaps.push(format!("herdr does not say what runs in pane {id}")); }
                }
                match api.agent_get(id) { Ok(Some(a)) if ["working", "unknown"].contains(&a.s("agent_status")) => c.gaps.push(format!("the agent in pane {id} is {}", a.s("agent_status"))), Err(e) => c.gaps.push(format!("agent of pane {id}: {}", e.message)), _ => {} }
            }
        }
    }
    // Every process that carries the token is tied, but the agent and its shell carry it too: where herdr cannot say which ones
    // are the pane's own, none is taken for tied (and none is ended): the gap keeps the cancel open.
    if !cfg!(target_os = "linux") { c.gaps.push("its token cannot be looked for here (needs /proc)".into()); } else if !blind { launched.extend(with_env(window::ENV, |v| v == m.claim)); }
    launched.retain(|p| !own.contains(p) && !this_program(*p));
    launched.sort(); launched.dedup();
    c.tied = launched.iter().map(|p| (*p, proc_start(*p as i64))).collect();
    let (mut seen, held) = (vec![], folders(t));
    for p in held.iter().flat_map(|d| in_folder(d).into_iter().chain(holding(d))) {
        if own.contains(&p) || launched.contains(&p) || seen.contains(&p) || this_program(p) || runs_under(p, &shells) { continue; }
        seen.push(p); c.strays.push(found_where(p));
    }
    c
}
/// Ends what is tied to the step, asked and then forced, each only while its start still names it; what would not end and what
/// has no tie are named.
pub fn end_tied(t: &Task) -> Ended { end_census(&scan(t)) }
pub fn end_census(c: &Census) -> Ended {
    let (mut out, left) = (Ended::default(), end_seen(&c.tied));
    for (p, _) in &c.tied { let w = crate::herdr::busy::found(*p as i64); if left.contains(p) { out.left.push(format!("{w}, which would not end")); } else { out.ended.push(w); } }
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
