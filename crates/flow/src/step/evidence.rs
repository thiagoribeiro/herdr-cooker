//! What Herdr (asked, and answering) says about a step's row: the evidence the contract's `reconcile` takes. A row
//! existing is nothing; an agent in the row's own pane is `Live`; only an authenticated listing that holds no pane and no
//! agent of the row, or its pane with nothing but its shell, is an end. Anything else (a refused question, another's
//! pane, a program still being started) is `Nothing`: the step stays unknown and its unit stays held.
use crate::exec::launch::Evidence;
use crate::exec::status::{Proof, ProofKind, Status};
use crate::flow::live::terminals;
use crate::flow::task::h;
use crate::json::*;
use crate::runner::runner_alive;
use crate::store::files::marker_alive;
use crate::store::tasks::Task;

/// Is the row's own start or restart still on its way? Then an agent that is not there yet proves nothing.
pub fn starting(t: &Task) -> bool { runner_alive(t) || marker_alive(t.at("launching")) || ["todo", "queued", "starting", "setup"].contains(&t.s("stage")) }
fn ended(t: &Task, status: Status, how: &str) -> Evidence {
    let kind = if status == Status::Launching && !t.b("startedAgentAt") { ProofKind::NeverStarted } else { ProofKind::SessionGone };
    Evidence::Ended(Proof::new(kind, &format!("herdr: {how} (task {})", t.s("id"))))
}
pub fn of(t: &Task, status: Status) -> Evidence {
    let (pane, terms, api) = (t.at("link").t("pane"), terminals(t), h(t));
    if pane.is_empty() { // no pane was ever made: its start failed before anything ran (not so with an intent to make one: window.rs)
        return if t.s("stage") == "failed" && !t.b("paneIntent") && !t.b("startedAgentAt") && !starting(t) { ended(t, status, "its start failed before a pane was made") } else { Evidence::Nothing };
    }
    let Ok(panes) = api.panes(None) else { return Evidence::Nothing };
    let Some(p) = panes.iter().find(|p| p.s("pane_id") == pane) else {
        // Gone: no pane lists a terminal of the row (it was not moved) and no agent has its name. A row that never saw a terminal cannot say.
        let named = |a: &Value| t.at("link").b("agent") && a.s("name") == t.at("link").s("agent");
        let moved = panes.iter().any(|p| terms.contains(&p.t("terminal_id")));
        return match api.agents() { Ok(all) if !terms.is_empty() && !moved && !all.iter().any(named) && !starting(t) => ended(t, status, "its pane and terminal are gone"), _ => Evidence::Nothing };
    };
    if !terms.is_empty() && !terms.contains(&p.t("terminal_id")) { return Evidence::Nothing; } // another terminal holds the pane's id: not its end
    match api.agent_get(&pane) {
        Ok(Some(a)) if t.at("link").b("agent") && a.s("name") != t.at("link").s("agent") => Evidence::Nothing, // another's agent
        Ok(Some(_)) => Evidence::Live(t.t("id")),
        Ok(None) if !starting(t) && api.pane_idle(&pane) => ended(t, status, "its pane holds no agent and runs only its shell"),
        _ => Evidence::Nothing,
    }
}
