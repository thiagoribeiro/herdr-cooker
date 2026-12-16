//! The task's live summary and its timeline in the task panel, drawn only from its `snap` (board/data.rs): the summary
//! with its age, or `stale` and why when the last try to make it again failed; then what happened, oldest first, each
//! with its age (a turn's start and end, a turn you typed, a check, a commit, a state, an error, a hand-over, an
//! approval, a question). With the journal off the timeline says so. Beside the list only its newest lines show.
use super::kit::{Kit, Part};
use super::Ctx;
use crate::json::*;
use crate::shown::ink::{Ink, Inked};
use crate::shown::words::age;

/// How many events show beside the list.
const BESIDE: usize = 6;
/// An event in a few words.
pub fn words(e: &Value) -> String {
    let by = |w: &str| if e.s("by") == "outside" { format!("{w}: typed in its own box") } else { w.into() };
    match e.s("type") {
        "agent.started" => by("Turn started"),
        "agent.turn_ended" => "Turn ended".into(),
        "human.intervened" => "You typed into the agent's box".into(),
        "check.completed" => format!("Check {}", if e.s("outcome") == "pass" { "passed" } else { "failed" }),
        "agent.committed" => format!("{} committed", crate::text::many(e.i("commits").max(0) as usize, "commit")),
        "task.state_changed" => format!("Now {}", e.s("to")),
        "agent.error" => "The agent stopped on an error".into(),
        "task.error" => format!("Error in {}", e.s("stage")),
        "agent.fallback" => "Another agent took over".into(),
        "plan.approved" => "Plan approved".into(),
        "human.approved" => "Approved to merge".into(),
        "decision.requested" => "The agent asks you to decide".into(),
        "review.completed" => format!("Review: {}", e.s("outcome")),
        other => other.into(),
    }
}
/// Returns whether something is shorter here than on the full screen.
pub fn timeline(k: &mut Kit, c: &Ctx, r: &Obj) -> bool {
    let (snap, mut cut) = (r.at("snap"), false);
    let live = snap.at("live");
    if live.b("summary") {
        let when = if live.b("error") { Inked::of(format!("stale: {}", live.s("error")), Ink::Yellow) } else { Kit::dim(format!("{} ago", age(c.now - live.i("at")))) };
        let mut lines = vec![k.head("Summary", None)];
        lines.extend(k.wrap(live.s("summary")).into_iter().map(|l| l.role("text")));
        lines.push(when);
        k.part(lines);
    }
    let tl = snap.at("timeline");
    if tl.b("off") { k.part(vec![k.head("Timeline", None), Kit::dim("off (board.journal)")]); return cut; }
    let events = tl.arr("events");
    if events.is_empty() { return cut; }
    let rows: Vec<Inked> = events.iter().map(|e| Inked::plain(words(e)).add(Kit::dim(format!(" · {} ago", age(c.now - e.i("at")))))).collect();
    let shown = if c.full { rows.clone() } else { rows[rows.len().saturating_sub(BESIDE)..].to_vec() };
    cut |= shown.len() < rows.len() || tl.b("cut");
    let mut p = Part::of(std::iter::once(k.head("Timeline", None)).chain(shown.iter().map(|l| l.cut(k.w))).collect());
    let (head, all) = (k.head("Timeline", None), shown.clone());
    p.at = Some(Box::new(move |n| if n < 2 { vec![] } else { std::iter::once(head.clone()).chain(all[all.len().saturating_sub(n - 1)..].iter().cloned()).collect() }));
    p.pri = 2; p.min = 0; p.name = "timeline";
    k.parts.push(p);
    cut
}
