//! The hint line at the bottom: what matters right now, the main thing first, at most four. Each one says what the key
//! does and to what: "this task" is the selected one. A hint is a key and its words, and may say whether it stays when
//! only one fits and shorter words for a window too narrow for the usual ones (and, for a draft, shortest ones yet: the
//! shorter words still name who gets it).
use super::chat::{chat_up, Who};
use super::textbox::draft_task;
use crate::board::keys::{hint, name, pair, K};
use crate::board::state::{Mode, State};
use crate::board::update::actions::{attempt_now, choosing};
use crate::json::*;
use crate::shown::ink::Ink;
use crate::board::update::resolve::{resolve, Act, Fin};
use crate::shown::states::is_agent;

/// `lit`: words of `words` drawn in `tint` (a heading's coordinator's name, in its colour).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hint { pub key: String, pub words: String, pub stays: bool, pub short: String, pub shortest: String, pub lit: String, pub tint: Ink }
fn h(p: (String, String)) -> Hint { Hint { key: p.0, words: p.1, ..Default::default() } }
fn hk(k: K, words: &str) -> Hint { h(hint(k, Some(words))) }
fn plain(key: String, words: &str) -> Hint { Hint { key, words: words.into(), ..Default::default() } }
/// What esc goes back from right now, with nothing typed.
pub fn esc_step(s: &State) -> &'static str { if s.full || s.auto_open { "back to the list" } else if !s.filter.is_empty() { "clear the filter" } else if s.archive_view { "back to the board" } else { "" } }
/// The hints. Also says whether the chat's own key is on the line while the message is hidden (it outlasts others).
pub fn hints(s: &State, r: Option<&Obj>, who: Option<&Who>) -> (Vec<Hint>, Option<Hint>) {
    let more = h(hint(K::Menu, None));
    let (enter, esc, tab) = (name(K::Enter), name(K::Back), name(K::Delegate));
    let put = plain(esc.clone(), "put away");
    let line = h(hint(K::Newline, None));
    let arrows = { let (u, d) = (name(K::Up), name(K::Down)); if u.chars().count() + d.chars().count() > 2 { format!("{u} {d}") } else { format!("{u}{d}") } };
    let up = who.map(|w| w.said && chat_up(s, Some(w))).unwrap_or(false);
    let key: Vec<Hint> = if chat_key_on(s, r) { vec![hk(K::ChatMessage, &format!("{} the latest message", if up { "hide" } else { "show" }))] } else { vec![] };
    let chat_key = if up { None } else { key.first().cloned() };
    if s.ask.is_some() { return (vec![], chat_key); }
    // After esc at the top (which closes nothing) the line names the key that does. A running Coordinator is no part of
    // this board (the popup, the web board and `coordinator tell` share it): it keeps running, and the line says so, in
    // shorter words in a narrow window, never left out.
    if let Some((_, by_esc)) = s.closing {
        let runs = ["starting", "working", "blocked", "idle"].contains(&s.data.coord.state.as_str());
        let (key, keeps, stays) = (name(K::Close), if runs { " · the Coordinator keeps running" } else { "" }, if runs { " · the Coordinator stays" } else { "" });
        let (w, short) = if by_esc { (format!("{key} closes the board{keeps}"), format!("{key} closes the board{stays}")) } else { (format!("Press {key} again to close the board{keeps}"), format!("{key} again closes the board{stays}")) };
        let shortest = if !runs { String::new() } else if by_esc { format!("{key} closes{stays}") } else { format!("{key} again closes{stays}") };
        return (vec![Hint { key: String::new(), words: w, stays: false, short, shortest, ..Default::default() }], chat_key);
    }
    if s.menu.is_some() { let found = !crate::board::update::menu::words(s).is_empty(); return (vec![plain(arrows, "pick a key"), plain(enter, "press it"), plain(esc, if found { "clear the words" } else { "close the menu" }), plain(String::new(), "type to find")], chat_key); }
    if !crate::board::update::skills::shown(s).is_empty() { return (vec![plain(arrows, "pick a skill"), plain(format!("{tab} {enter}"), "put it in the box"), plain(esc, "close the list")], chat_key); }
    if s.flows.is_some() { return (flows_hints(s, &arrows, &enter, &esc), chat_key); }
    if let Some(e) = &s.editing {
        return (if !e.typing.is_empty() { vec![plain(enter, "save this value"), plain(esc, "leave it as it is")] } else { vec![plain(pair(K::Up), "move"), plain(enter, "change"), plain(name(K::PutBack), "put back"), plain(esc, if e.whose.mine() { "back to the list" } else { "back to the task" })] }, chat_key);
    }
    if s.mode == Mode::Find { return (vec![plain(enter, "keep the filter"), plain(esc, "cancel")], chat_key); }
    // While you type: what the keys do with your words, and who gets them. A reply names its task by its tag: the
    // words are locked to it while the list may be scrolled to others, and the box's edge names no one.
    let head = crate::board::update::coords::talking(s);
    if !s.value().is_empty() {
        if let Some(c) = &head { return (vec![Hint { key: enter, words: format!("send to {}", c.name), stays: false, short: "send".into(), shortest: "send".into(), lit: c.name.clone(), tint: c.ink() }, line, put], chat_key); }
        if let (true, Some(r)) = (s.reply, r) {
            let (fresh, t) = (!r.b("host") && ["todo", "progress"].contains(&r.s("stage")), draft_task(s, r));
            let (w, short) = if crate::board::update::actions::has_agent(r) { (format!("send to {t}'s agent"), format!("send to {t}")) } else if fresh { (format!("send, and start an agent on {t}"), format!("send to {t}")) } else if let Some(c) = crate::board::update::top::top(s) { (format!("send to {}, about {t}", c.name), format!("send to {}", c.name)) } else { (format!("add to {t}'s description"), format!("add to {t}")) };
            return (vec![Hint { key: enter, words: w, stays: false, short, shortest: "send".into(), ..Default::default() }, line, put], chat_key);
        }
        if let Some(c) = crate::board::update::top::top(s) { return (vec![Hint { key: enter, words: format!("send to {}", c.name), stays: false, short: "send".into(), shortest: "send".into(), ..Default::default() }, line, put], chat_key); }
        return (vec![plain(enter.clone(), "add it as a task"), plain(tab, "add it and put an agent on it"), line, put], chat_key);
    }
    // The popup closes on its last esc: it says so, last on the line (not while esc would hide the chat's message).
    let closes = esc_step(s).is_empty() && s.ctx.popup && !crate::board::update::chat::shown(s);
    let back: Vec<Hint> = if !esc_step(s).is_empty() { vec![plain(esc.clone(), esc_step(s))] } else if closes { vec![Hint { key: esc.clone(), words: "close".into(), stays: true, ..Default::default() }] } else { vec![] };
    let leave: Option<Vec<Hint>> = if s.full { let mut v = vec![]; if s.panel_length > s.panel_height { v.push(Hint { key: arrows.clone(), words: "scroll the task".into(), stays: true, ..Default::default() }); } v.extend(back.clone()); Some(v) } else { None };
    if s.job().is_some() { let mut v = vec![hk(K::Stop, "stop sending this"), plain(enter, "take the words back to change")]; v.extend(leave.unwrap_or(vec![more])); return (v, chat_key); }
    if let Some(a) = s.auto() { return (auto_hints(s, a, &back, &more), chat_key); }
    if let Some(w) = crate::board::update::heads::says(s) {
        // A machine's or a repo's heading: space talks to its coordinator, and back.
        // Space on a row talks to its coordinator; on the one it talks to, back to the top row's (none on the top row).
        let here = crate::board::update::coords::of_head(s, &s.sel);
        let talk = if super::chat_title::coordinator(s) == here { (s.sel != crate::board::update::top::top_id(s)).then(|| Hint { stays: true, ..hk(K::Talk, &back_words(s)) }) } else { here.filter(|c| head.as_ref() != Some(c)).map(|c| Hint { lit: c.name.clone(), ..hk(K::Talk, &format!("talk to {}", c.name)) }) };
        // Enter folds and unfolds it; the open key goes into its coordinator, where it has one.
        let fold = crate::board::update::heads::fold_says(s);
        let mut v: Vec<Hint> = (!fold.is_empty()).then(|| hk(K::Enter, &fold)).into_iter().collect();
        if !w.is_empty() { v.push(hk(K::Open, &w)); }
        // A coordinator's row names both of autopilot's keys (update/pilot.rs).
        // A coordinator's row: started and stopped as an agent is, and its autopilot's own key.
        if let Some(c) = crate::board::update::pilot::selected(s) { v.push(hk(K::Delegate, "start")); v.push(hk(K::Stop, "stop")); v.push(hk(K::Pilot, if crate::board::update::pilot::on(s, &c) { "autopilot off" } else { "autopilot" })); }
        v.extend(back); v.extend(key);
        match talk { Some(t) if t.stays => { v.push(t) } Some(t) => { v.insert(0, t); v.push(more) } None => v.push(more) }
        // A project's row: the whole project to the archive; in the archive, back (update/archive_project.rs). It gives
        // way first: past the line's six it is the web board's button alone, and the ? menu's line.
        let archive = crate::board::update::archive_project::says(s);
        if !archive.is_empty() { let at = if v.len() < 6 { v.len() - 1 } else { v.len() }; v.insert(at, hk(K::Archive, archive)); }
        return (v, chat_key);
    }
    let Some(r) = r else { let mut v = back; v.extend(key); v.push(more); return (v, chat_key); };
    let tail: Vec<Hint> = leave.clone().unwrap_or_else(|| vec![if s.reply { Hint { stays: true, ..hk(K::Talk, &back_words(s)) } } else { more.clone() }]);
    let mid: Vec<Hint> = if leave.is_some() { vec![] } else { back };
    // The main things first, as many as the line has room for, each made into words only when it is taken.
    let room = (4 + usize::from(closes)).saturating_sub(tail.len() + mid.len());
    // While you talk to this task's agent, space is in the tail: it goes back to the Coordinator.
    let talk = name(K::Talk);
    let mut main: Vec<Hint> = actions(s, r).filter(|x| !(s.reply && !r.b("archivedAt") && x.key == talk)).take(room).collect();
    // The first hint that names it says whose agent, "this task's"; after that it is "the agent".
    let mut named = false;
    for x in main.iter_mut() { if named { x.words = x.words.replace("this task's agent", "the agent"); } named = named || x.words.contains("this task"); }
    let mut out = main; out.extend(mid); out.extend(key); out.extend(tail);
    (out, chat_key)
}
/// One of a task's actions before it is put in words: the card takes the first (view/card.rs), the hint line as many
/// as it has room for. Each is made into a hint only when it is taken.
enum Cand { Key(K), Says(K, &'static str), Attempt(String), Does(K, Act), Link(&'static str) }
impl Cand {
    fn hint(self) -> Hint {
        match self {
            Cand::Key(k) => h(hint(k, None)),
            Cand::Says(k, w) => hk(k, w),
            Cand::Attempt(l) => hk(K::Open, &format!("open attempt {l}'s agent")),
            Cand::Does(k, a) => Hint { short: a.short(), ..hk(k, &a.hint()) },
            Cand::Link(what) => hk(K::OpenLink, &format!("open its {what}")),
        }
    }
}
/// What can be done with the task `r` now, the main thing first: from its own row alone, whichever row is selected and
/// whoever the chat talks to.
pub fn actions(s: &State, r: &Obj) -> impl Iterator<Item = Hint> {
    use Cand::*;
    let agent_on = is_agent(r);
    let reply = || if agent_on { Key(K::Talk) } else { Says(K::Talk, "talk about this task") };
    let st = |x: &str| r.s("stage") == x;
    let at = if choosing(s, r) { attempt_now(s, r) } else { None };
    let main: Vec<Cand> = if r.b("archivedAt") { vec![Key(K::Archive), Says(K::Stop, "remove this task")] }
        else if let Some(c) = at.as_ref().filter(|_| !st("pick")) { vec![Attempt(c.t("letter")), Key(K::NextAttempt), reply(), Key(K::Stop)] }
        else if let Some(v) = answers(s, r, reply()) { v }
        else if agent_on && r.s("state") == "blocked" { vec![if r.s("kind") == "question" { Says(K::Talk, "answer this task's agent") } else { reply() }, Key(K::Open)] }
        else if let Some((what, _)) = crate::board::update::link::of(r).filter(|_| st("done")) { let mut v = vec![Link(what), reply()]; if agent_on { v.push(Key(K::Open)); } v }
        else if agent_on && r.s("state") == "working" { vec![Key(K::Open), reply(), Key(K::Stop)] }
        else if agent_on { vec![Key(K::Open), reply()] }
        else if r.s("state") == "working" { vec![Key(K::Delegate), Says(K::Stop, "put it back in to do")] }
        else { vec![Key(K::Delegate), reply()] };
    main.into_iter().map(Cand::hint)
}
/// Yes and send back as resolve.rs decides them, the main one first, with what goes beside them. None: neither does
/// anything here.
fn answers(s: &State, r: &Obj, reply: Cand) -> Option<Vec<Cand>> {
    use Cand::*;
    let (y, b) = (resolve(s, K::Yes, Some(r)), resolve(s, K::SendBack, Some(r)));
    if y.is_none() && b.is_none() { return None; }
    // A failure already sent: its agent works on it.
    if b == Some(Act::Fix { sent: true }) { return Some(vec![Key(K::Open), reply, Key(K::Stop)]); }
    let bh = b.clone().filter(|a| a.shown()).map(|a| Does(K::SendBack, a));
    // Beside a send back, yes takes the work as it stands.
    let yh = y.clone().filter(|a| a.shown()).map(|a| if bh.is_some() && matches!(a, Act::Again { .. }) { Says(K::Yes, "retry as it is") } else { Does(K::Yes, a) });
    let with = match (&y, &b) {
        (Some(Act::Finish(Fin::Chat)), _) => return Some([Some(Says(K::Talk, "answer this task's agent")), yh, Some(Key(K::Open))].into_iter().flatten().collect()),
        (_, Some(Act::Continue)) => vec![Key(K::Open)],
        (Some(Act::Pick(l)), _) => vec![Key(K::NextAttempt), Attempt(l.clone())],
        (Some(Act::Plan), _) => vec![Says(K::Talk, "send the plan back with your words"), Says(K::Panel, "read the whole plan")],
        (Some(Act::Finish(Fin::Stuck)), _) => vec![Key(K::Open), reply],
        (Some(Act::Behind(_) | Act::Permission), _) | (None | Some(Act::Again { .. }), None | Some(Act::Needs(_))) => vec![reply, Key(K::Open)],
        _ => vec![reply],
    };
    let yes_first = matches!(y, Some(Act::Merge { anyway: false, again: false } | Act::Pick(_) | Act::Plan));
    let pair = if yes_first { [yh, bh] } else { [bh, yh] };
    Some(pair.into_iter().flatten().chain(with).collect())
}
/// The chat's own key is on the line and in the menu: there is a message to show or hide, and the chat is not folded.
pub fn chat_key_on(s: &State, r: Option<&Obj>) -> bool { !s.chat_folded && super::chat::chat_said(s, r) }
/// The hint line on an automation's row: only keys that act there, the main thing first.
fn auto_hints(s: &State, a: &Obj, back: &[Hint], more: &Hint) -> Vec<Hint> {
    let mut act = vec![hk(K::Talk, &format!("turn this automation {}", if a.b("on") { "off" } else { "on" }))];
    if a.b("on") { act.push(hk(K::Delegate, "fire it now")); }
    act.push(hk(K::Stop, "remove it"));
    if s.ctx.web { let mut v = act; if !s.auto_open { v.extend(back.iter().cloned()); } return v; }
    if !s.auto_open {
        let mut v = vec![plain(name(K::Enter), "open this automation")];
        v.extend(act);
        if crate::board::update::autos::can_set(a) { v.push(hk(K::Settings, "its settings")); }
        if back.is_empty() { v.push(more.clone()); } else { v.extend(back.iter().cloned()); }
        return v;
    }
    let all = crate::board::update::autos::firings(a);
    let f = usize::try_from(s.auto_at).ok().and_then(|n| all.get(n));
    let mut v = vec![];
    if !all.is_empty() { v.push(plain([name(K::Up), name(K::Down)].join(""), "pick a firing")); }
    if f.map(|f| f.b("task")).unwrap_or(false) { v.push(plain(name(K::Enter), "go to its task")); }
    v.extend(act.into_iter().take(2));
    v.push(Hint { key: name(K::Back), words: "back to the list".into(), stays: true, ..Default::default() });
    v
}
/// Space again: back to the top row's coordinator (All machines', or the one machine's).
fn back_words(s: &State) -> String { crate::board::update::top::top(s).map(|t| format!("back to {}", t.name)).unwrap_or_else(|| "back".into()) }
/// The workflows screen's: what the keys do on the line it stands on.
fn flows_hints(s: &State, arrows: &str, enter: &str, esc: &str) -> Vec<Hint> {
    use crate::board::update::flows::{attempt, run, session, step};
    let words = |k: K| crate::board::update::flows::words(s, k);
    let mut v = vec![plain(arrows.into(), "move")];
    if run(s).is_none() { v.push(plain(enter.into(), "start the workflow you picked")); } else if !s.value().is_empty() { v.push(plain(enter.into(), "send the run back with these words")); }
    if step(s).is_some_and(|x| x.b("retry")) { v.push(hk(K::Yes, "try this step again")); } else if words(K::Yes).is_some() { v.push(hk(K::Yes, "approve")); }
    if words(K::SendBack).is_some() { v.push(hk(K::SendBack, "fix")); }
    if words(K::Stop).is_some() { v.push(hk(K::Stop, "cancel")); }
    if attempt(s).is_some_and(|a| session(s, a).is_ok()) { v.push(hk(K::Open, "open its session")); }
    v.push(Hint { stays: true, ..plain(esc.into(), "back") });
    v
}
