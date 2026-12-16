//! The window between making a step's pane and saving its link. The pane is made with the launch's claim in its
//! environment (`HERDR_COOKER_STEP`, `--env`: atomic with the pane), and the row saves `paneIntent` before the call. A row with
//! an intent and no link finds its pane again by that token, in the unit's space: exactly one pane is its own and is adopted;
//! none, several or one that cannot be read is NOT a proof that nothing was made, so nothing is made again and the step
//! stays unknown. A title or a label is never an identifier.
use super::mark;
use crate::err::Res;
use crate::herdr::cli::HRes;
use crate::herdr::Herdr;
use crate::json::*;
use crate::runner::Guard;
use crate::store::files::board_env;
use crate::store::tasks::{get, update_wait, Change, Task};

/// The variable a step's pane is made with: its value is the launch's claim.
pub const ENV: &str = "HERDR_COOKER_STEP";
pub enum Found { One(Value), None, Unsure(String) }
/// The panes of a space as they stand towards a launch's token: the step's own, other panes (their environment read), and the
/// ones herdr cannot say anything of (their environment is not readable: any may be the step's).
#[derive(Default)]
pub struct Panes { pub own: Vec<Value>, pub others: Vec<Value>, pub unread: Vec<Value> }
/// The one place a pane is told to be a step's: its environment has the token.
pub fn sort(api: &Herdr, ws: &str, token: &str) -> HRes<Panes> {
    let mut out = Panes::default();
    for p in api.panes(Some(ws))? {
        match api.pane_env(p.s("pane_id"), ENV) { Some(Some(v)) if v == token => out.own.push(p), Some(_) => out.others.push(p), None => out.unread.push(p) }
    }
    Ok(out)
}
/// The panes of space `ws` made for `token`. A pane herdr cannot say anything of makes the answer unsure: it may be the one.
pub fn find(api: &Herdr, ws: &str, token: &str) -> Res<Found> {
    let mut p = sort(api, ws, token)?;
    let unread: Vec<String> = p.unread.iter().map(|p| p.t("pane_id")).collect();
    Ok(match (p.own.len(), unread.is_empty()) {
        (1, true) => Found::One(p.own.remove(0)),
        (0, true) => Found::None,
        (1, false) | (0, false) => Found::Unsure(format!("{} of its space cannot be read", unread.join(", "))),
        _ => Found::Unsure(format!("{} panes carry its token", p.own.len())),
    })
}
fn unsure(why: &str) -> crate::err::Error { crate::err::Error::new(format!("Could not tell which pane is its own ({why}): none is made again. Close the pane it made, or ask for the step again by a new attempt.")) }
/// The pane a task's agent works in: a split of `from` (its space is open). A step's is made once, with the token: with an intent
/// saved already, the one it made is found (or the step is unsure), never a second.
pub fn pane(api: &Herdr, g: &mut Guard, t: &Task, from: &Value, cwd: &str) -> Res<Value> {
    let Some(m) = mark::of(t) else { return Ok(api.pane_split(from.s("pane_id"), cwd, "right", &board_env())?) };
    if t.b("paneIntent") {
        return match find(api, t.at("paneIntent").s("workspace"), &m.claim)? { Found::One(p) => Ok(p), Found::None => Err(unsure("an earlier try may have made it")), Found::Unsure(w) => Err(unsure(&w)) };
    }
    g.set(|t| t.put("paneIntent", json!({ "workspace": from.at("workspace_id"), "from": from.at("pane_id") })))?;
    let mut env = board_env();
    env.push((ENV.into(), m.claim));
    Ok(api.pane_split(from.s("pane_id"), cwd, "right", &env)?)
}
/// Recovery: a row with an intent and no link takes the pane it made, when exactly one is found. Anything else changes nothing.
pub fn adopt(t: &Task) -> Res<Task> {
    let Some(m) = mark::of(t).filter(|_| t.b("paneIntent") && !t.at("link").b("pane")) else { return Ok(t.clone()) };
    let Found::One(p) = find(&crate::flow::task::h(t), t.at("paneIntent").s("workspace"), &m.claim)? else { return Ok(t.clone()) };
    update_wait(t.s("id"), 10000, |t| { if t.at("link").b("pane") { return Ok(Change::Keep); } crate::delegate::jobs::link_pane(t, &p, "", false); Ok(Change::Write) })?;
    Ok(get(t.s("id")).unwrap_or_else(|| t.clone()))
}
