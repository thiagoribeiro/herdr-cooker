//! A task's conversation as the board shows it: its agent's, or its reviewer's while the task is under review. Only
//! the words (agents/talk.rs): what was sent to the program and what it said. The same reading for this machine's
//! board and for the one another machine asks for (remote/).
use super::send::prompt_tail;
use crate::agents::talk::{can_read_talk, talk_of};
use crate::json::*;
use crate::store::repos::cwd_of;
use crate::store::said_by::senders;
use std::path::Path;

/// Whose session is the task's active one, the one its chat reads, its card names and going into it opens: "reviewer"
/// from the moment a review starts until it ends, else "agent" (the planner while it plans: the agent's link is the
/// planner's then). The role stands even when its pane is gone: a missing reviewer is never stood in for by the agent.
pub fn talker(t: &Obj) -> &'static str { if ["reviewing", "reviewneeds"].contains(&t.s("stage")) { "reviewer" } else { "agent" } }
/// { who, kind, readable, list }. `list`: [{ who, text, at }], oldest first: `who` is "them" for what the program said,
/// and who typed what was sent to it, "you", "coordinator" or "board" (store/said_by.rs). Each text is cut to `most`
/// characters (what goes to another machine is kept small).
pub fn task_talk(t: &Obj, keep: usize, most: usize) -> Value {
    let who = talker(t);
    let kind = if who == "reviewer" { t.at("link").at("reviewer").t("kind") } else { t.t("agent") };
    if who == "reviewer" && kind.is_empty() { return json!({ "who": who, "kind": kind, "readable": true, "list": [] }); }
    if !can_read_talk(&kind) { return json!({ "who": who, "kind": kind, "readable": false, "list": [] }); }
    json!({ "who": who, "kind": kind, "readable": true, "list": sent_by(t, who, &kind, keep).into_iter().map(|m| {
        let text = if m.said.text.chars().count() > most { format!("{}…", m.said.text.chars().take(most).collect::<String>()) } else { m.said.text };
        json!({ "who": m.by, "at": m.said.at, "text": text })
    }).collect::<Vec<_>>() })
}
/// One entry of a conversation: `by` is "them" for what the program said, else who typed it (store/said_by.rs);
/// `noted`: the board noted it typed these words (a text nobody noted was typed into the program's own box).
pub struct Sent { pub said: crate::agents::talk::Said, pub by: String, pub noted: bool }
/// The last `keep` entries of a role's conversation ("agent" or "reviewer", read with the program `kind`), oldest
/// first, without what the board adds to every prompt it sends (the closing-note rule). Empty when it cannot be read.
pub fn sent_by(t: &Obj, who: &str, kind: &str, keep: usize) -> Vec<Sent> {
    let cwd = cwd_of(t);
    let said = if who == "reviewer" { talk_of(kind, None, t.s("reviewSession"), &cwd, keep) } else { talk_of(kind, t.so("transcript").map(Path::new), t.s("session"), &cwd, keep) }.unwrap_or_default();
    let tail = if who == "agent" && said.iter().any(|m| m.you) { prompt_tail(t) } else { String::new() };
    let senders = senders(t.s("id"));
    let mut pairs = senders.pairs(&said.iter().filter(|m| m.you).map(|m| (m.text.as_str(), m.at)).collect::<Vec<_>>()).into_iter();
    said.into_iter().map(|mut m| {
        if !m.you { return Sent { said: m, by: "them".into(), noted: false }; }
        let p = pairs.next().flatten();
        let by = p.map_or(senders.unnoted(&m.text), |j| senders.by(j)).to_string();
        if !tail.is_empty() && m.text.ends_with(&tail) { m.text = m.text[..m.text.len() - tail.len()].trim().to_string(); }
        Sent { said: m, by, noted: p.is_some() }
    }).collect()
}
