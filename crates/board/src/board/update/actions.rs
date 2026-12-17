//! What you do to the selected task: send what you typed, put an agent on it, undo; who you talk to; the panel (yes,
//! send back, stop, remove, archive and pin: answer.rs). Each records what to do as a job (job.rs) and says nothing it cannot know
//! yet: what happened is said when the job answers.
use super::ask::confirm;
use super::keys::read_only;
use super::list::{relist, step};
use super::Effect;
pub use super::answer::{archive_selected, pick_selected, pin, remove, send_back, stop, yes};
use crate::attempts::words::standing_of;
use crate::board::job::Job;
use crate::board::keys::key_name;
use crate::board::state::{State, Valid};
use crate::board::tags::name_say;
use crate::json::*;
use crate::shown::ink::Ink;
use crate::shown::states::is_agent;
use crate::shown::words::clean;

pub fn name(s: &State, r: &Obj) -> String { name_say(r, &s.data.keys, &s.scope, 40) }
pub fn go(_s: &mut State, j: Job, fx: &mut Vec<Effect>) { fx.push(Effect::Run(j)); }
pub(super) fn far(s: &State, r: &Obj, action: &str, extra: Value, quiet: bool) -> Job {
    let m = s.remotes.get(r.s("host")).map(|m| m.machine.clone()).unwrap_or_default();
    let mut req = obj(extra); req.put("id", r.t("rid"));
    Job::Far { machine: m, host: r.t("host"), action: action.into(), req: Value::Object(req), quiet }
}
/// The same action on whichever machine has the task, said while it is on its way there.
pub(super) fn act(s: &mut State, r: &Obj, action: &str, extra: Value, local: Job, fx: &mut Vec<Effect>) {
    if r.b("host") {
        let doing = match action { "pin" => if r.b("pinned") { "Unpinning" } else { "Pinning" }, "archive" => "Archiving", "restore" => "Restoring", "delegate" => "Putting an agent on", "stop" => "Stopping", "clear" => "Removing", "approve" => "Merging", "set" => "Changing a setting of", _ => "Sending to" };
        let tag = crate::board::tags::id_say(r, &s.data.keys, &s.scope);
        s.flash(format!("{doing} {tag} on {}…", r.s("host")), Ink::Muted);
        fx.push(Effect::Run(far(s, r, action, extra, false)));
    } else { fx.push(Effect::Run(local)); }
}
/// A reply to this task goes to an agent of its own (not, with its task named, to the Coordinator).
pub fn has_agent(r: &Obj) -> bool { is_agent(r) && (r.b("host") || crate::flow::task::is_agent_task(r) || crate::flow::git::cleaned_up(r) || r.s("stage") == "attempts") }

// ---- enter and tab ---------------------------------------------------------------------------------------------------
pub fn enter(s: &mut State, text: &str, r: Option<&Obj>, fx: &mut Vec<Effect>) {
    if text.is_empty() { return; } // with nothing typed on a task's row, enter went into its agent (keys.rs) where it has one
    if let Some(t) = super::coords::talking(s) { let w = s.value(); return super::coords::send(s, &t, w.trim(), fx); }
    // Who gets it is who the chat names: the selected task's agent after space, the Coordinator otherwise.
    if s.reply { if let Some(r) = r {
        if r.b("archivedAt") { return s.flash(read_only(), Ink::Yellow); }
        if r.s("id") != s.reply_id { return s.flash("The task you were replying to is gone. Nothing was sent.", Ink::Yellow); }
    } }
    let words = s.value();
    let reply_to = if s.reply { r.cloned() } else { None };
    match &reply_to {
        // A reply to one of this machine's tasks that never had an agent starts one with that message.
        Some(r) if !r.b("host") && !is_agent(r) && ["todo", "progress"].contains(&r.s("stage")) => fx.push(Effect::Run(Job::Tell { id: r.t("id"), text: words.trim().to_string(), fresh: true })),
        Some(r) if has_agent(r) => {
            if r.b("host") { fx.push(Effect::Run(far(s, r, "tell", json!({ "text": words.trim() }), false))); } else { fx.push(Effect::Run(Job::Tell { id: r.t("id"), text: words.trim().to_string(), fresh: false })); }
            super::chat::note_sent(s, r.s("id"), words.trim()); // yours in its chat at once, not when it got there
        }
        _ => dispatch(s, words.trim(), false, reply_to.as_ref(), fx),
    }
    s.input.set_text("");
    if let Some(r) = &reply_to { super::needs::after_reply(s, r); }
}
pub fn tab(s: &mut State, text: &str, r: Option<&Obj>, fx: &mut Vec<Effect>) {
    // Words for a coordinator go with enter alone, and it decides what to start: the delegate key does nothing with them.
    if !text.is_empty() { if super::coords::talking(s).is_some() || s.talks_to_coord() || (s.reply && r.is_some()) || s.mode != crate::board::state::Mode::New { return; } let w = s.value(); dispatch(s, w.trim(), true, None, fx); s.input.set_text(""); return; }
    let Some(r) = r else { return };
    if r.b("archivedAt") { return s.flash(read_only(), Ink::Yellow); }
    let n = name(s, r);
    // One that waits for other tasks to be done starts by itself: early only on a yes.
    if r.s("stage") == crate::after::STAGE {
        let job = if r.b("host") { far(s, r, "delegate", json!({ "now": true }), false) } else { Job::Delegate { id: r.t("id"), name: n.clone(), now: true } };
        let why = if r.b("afterBlocked") { format!("It waits for you: {}.", r.s("afterBlocked")) } else { format!("It {}.", crate::after::waiting_words(r).unwrap_or_default()) };
        return confirm(s, format!("Start {n} now?"), job, Valid::Always, vec![("sayYes", "start now".into()), ("sayNo", "let it wait".into())], why, false);
    }
    act(s, r, "delegate", json!({}), Job::Delegate { id: r.t("id"), name: n, now: false }, fx);
}
/// What you typed, for the Coordinator: this machine's one long-lived agent, or another machine's (for a task of
/// theirs you have open, or when the words start with its name: "@vm-a fix the build"). With no Coordinator what you
/// type is added as a task, word for word.
pub fn dispatch(s: &mut State, text: &str, delegate: bool, about: Option<&Obj>, fx: &mut Vec<Effect>) {
    let named = crate::re!(r"^@?([A-Za-z0-9_.-]+)[:\s]\s*([\s\S]+)$").captures(text).map(|c| (c[1].to_string(), c[2].to_string()));
    let at_named = named.as_ref().filter(|(m, _)| s.all() && (text.starts_with('@') || text[m.len()..].starts_with(':'))).and_then(|(m, _)| s.remotes.get(m)).map(|m| m.machine.label.clone());
    let there = match about { Some(a) if a.b("host") => Some(a.t("host")), Some(_) => at_named, None => at_named.or_else(|| s.remotes.get(&s.scope).map(|m| m.machine.label.clone())) };
    if let Some(label) = there.filter(|l| s.remotes.contains_key(l)) {
        let named_here = named.as_ref().map(|(m, _)| *m == label).unwrap_or(false);
        let words = if about.map(|a| a.b("host")).unwrap_or(false) || !named_here { text.to_string() } else { named.unwrap().1 };
        let m = s.remotes[&label].machine.clone();
        // To the Coordinator of the machine whose board shows: the chat shows it as yours at once.
        if about.is_none() { if let Some(t) = super::coords::far_top(s).filter(|t| t.host == label) { super::chat::note_coord(s, &t, &words); } }
        fx.push(Effect::Run(Job::Dispatch { machine: m, text: words, delegate, about: about.filter(|a| a.b("host")).map(|a| a.t("rid")).unwrap_or_default(), to: String::new() }));
        fx.push(Effect::Load);
        return;
    }
    if !s.data.can_dispatch {
        if let Some(a) = about.filter(|a| !a.b("host")) { fx.push(Effect::Run(Job::Describe { id: a.t("id"), text: text.into() })); return; }
        fx.push(Effect::Run(Job::Add { cwd: s.ctx.cwd.clone(), text: text.into(), delegate }));
        return;
    }
    fx.push(Effect::Run(Job::CoordSend { cwd: s.ctx.cwd.clone(), text: text.into(), delegate, about: about.map(|a| a.t("id")).unwrap_or_default(), to: String::new() }));
    fx.push(Effect::Load);
}
/// Whose session going into a task opens: its reviewer's while it is under review (also one comparing its attempts,
/// with no agent pane of the task's own), the task's agent's, or its selected attempt's while one is picked
/// (attempts.rs). Its job opens it (delegate/open.rs). Err: why it has none to go into.
pub fn agent_target(s: &State, r: &Obj) -> Result<String, String> {
    let none = || format!("No agent has been on this yet. {} puts one on it.", key_name("delegate"));
    if r.b("host") { return if r.at("link").b("pane") || r.at("link").at("reviewer").b("pane") { Ok(r.t("id")) } else { Err(none()) }; }
    if crate::flow::talk::talker(r) == "reviewer" && r.at("link").at("reviewer").b("pane") { return Ok(r.t("id")); }
    if crate::flow::task::is_agent_task(r) { return Ok(r.t("id")); }
    match attempt_now(s, r) {
        Some(c) if crate::flow::task::is_agent_task(c) => Ok(c.t("id")),
        Some(c) => Err(format!("Attempt {} has no terminal {}.", c.s("letter"), if c.s("stage") == "queued" { "yet: it waits for a free slot" } else { "any more" })),
        None => Err(none()),
    }
}
/// Enter or a click on a task with nothing in the box: into its agent, when it has one to go into. False: nothing
/// opened (an archived task, one with no agent), and the key or the click does what it does without it.
pub fn open_if_agent(s: &mut State, r: &Obj, fx: &mut Vec<Effect>) -> bool {
    if r.b("archivedAt") { return false; }
    let Ok(id) = agent_target(s, r) else { return false };
    go_in(s, r, id, fx);
    true
}
/// Into the selected task's agent: its real herdr pane (attempts.rs: the selected attempt's while one is picked).
pub fn open_agent(s: &mut State, r: &Obj, fx: &mut Vec<Effect>) {
    if s.ctx.web { return super::web::open_agent(s, r, fx); }
    if r.b("archivedAt") { return open_panel(s); }
    match agent_target(s, r) { Ok(id) => go_in(s, r, id, fx), Err(why) => s.flash(why, Ink::Yellow) }
}
/// The job that goes into session `id` (agent_target) of the task `r`: here, or on the machine that has it.
pub(super) fn go_in(s: &mut State, r: &Obj, id: String, fx: &mut Vec<Effect>) {
    if s.ctx.web { return if r.b("host") { super::web::open_agent(s, r, fx) } else { super::web::open_at(s, r, id, fx) }; }
    if r.b("host") {
        // Looked at through herdr's web UI this terminal must not become that agent's: the way back would not get through.
        if s.guest || s.viewed { return s.flash(format!("In the web UI, pick its agent in the sidebar under {}: “{}”. From here herdr's key for the way back would not get through while the web UI shows this pane.", r.s("host"), clean(if r.b("title") { r.s("title") } else { r.s("rid") })), Ink::Yellow); }
        s.stick = r.t("id");
        s.flash(format!("{}: opening…", r.s("host")), Ink::Muted);
        // In a herdr window that machine's herdr puts it in front; outside one (plain SSH) this terminal attaches.
        let mut j = far(s, r, "reopen", json!({ "pane": r.at("link").t("pane"), "focus": s.ctx.in_herdr }), true);
        if let Job::Far { req, .. } = &mut j { req.as_object_mut().unwrap().put("pane", r.at("link").t("pane")); }
        return fx.push(Effect::Run(j));
    }
    s.stick = r.t("id"); // whatever the task becomes while you are in there, you come back to it
    fx.push(Effect::Run(Job::OpenAgent { id, popup: s.ctx.popup }));
}

// ---- the keys ----------------------------------------------------------------------------------------------------------
/// An agent is on it right now: at work, in a step of the finish line, waiting for you to answer it, or queued (for a
/// slot, or after other tasks: stop stops the waiting).
pub fn running(r: &Obj) -> bool {
    let live = crate::store::files::SLOT_STAGES.contains(&r.s("stage")) || ["asks", "plan"].contains(&r.s("stage"));
    (r.s("state") == "working" && (is_agent(r) || r.s("stage") == "progress")) || ["queued", crate::after::STAGE].contains(&r.s("stage")) || (is_agent(r) && live)
}
pub fn undo(s: &mut State, fx: &mut Vec<Effect>) {
    // A draft comes back only to whoever it was for: a reply stays a reply to that task, never a new task.
    if let Some(mut d) = s.draft_away.clone() {
        if !d.to.is_empty() && !s.items.iter().any(|r| r.s("id") == d.to && !r.b("archivedAt")) && super::coords::of_head(s, &d.to).filter(|_| super::coords::exists(s, &d.to)).is_none() {
            if !d.warned { d.warned = true; s.draft_away = Some(d); return s.flash(format!("The task that reply was for is gone. {} again brings the words back as a draft of their own.", key_name("undo")), Ink::Yellow); }
            d.to.clear();
        }
        let now = if s.reply && (s.current().is_some() || super::coords::talking(s).is_some()) { s.sel.clone() } else { String::new() };
        if d.to != now {
            let title = s.items.iter().find(|r| r.s("id") == d.to).map(|r| r.t("title")).or_else(|| super::coords::of_head(s, &d.to).map(|c| c.name)).unwrap_or_else(|| d.to.clone());
            let nm = format!("\"{}\"", crate::text::cut(&clean(&title), 40));
            s.draft_away = Some(d.clone());
            return s.flash(if d.to.is_empty() { format!("Those words were for {}. {} goes back to it, then {} brings them back.", super::top::top(s).map(|t| t.name).unwrap_or_else(|| "the top row's coordinator".into()), key_name("talk"), key_name("undo")) }
                else if !now.is_empty() { format!("Those words were for {nm}. Move to it, then {} brings them back.", key_name("undo")) }
                else if super::heads::is_head(&d.to) { format!("Those words were for {}. Select its row and press {}, then {} brings them back.", clean(&title), key_name("talk"), key_name("undo")) }
                else { format!("Those words were for the agent on {nm}. Select it and press {}, then {} brings them back.", key_name("talk"), key_name("undo")) }, Ink::Yellow);
        }
        s.draft_away = None;
        super::setup::away_home(s, &d);
        s.input.set_text(&d.text);
        return relist(s);
    }
    let Some(r) = s.archive_undo.take() else { return s.flash("Nothing to undo.", Ink::Muted) };
    let said = format!("Restored {}.", name(s, &r));
    act(s, &r, "restore", json!({}), Job::Restore { id: r.t("id"), said }, fx);
}
/// The one key that changes who you talk to: the selected task's agent, and back to the Coordinator.
pub fn flip_reply(s: &mut State, r: Option<&Obj>) {
    if s.reply && (r.is_some() || super::coords::talking(s).is_some()) { s.reply = false; s.panel_top = 0; return relist(s); }
    let Some(r) = r else { super::coords::flip(s); return };
    if r.b("archivedAt") { return s.flash(read_only(), Ink::Yellow); }
    s.reply = true; s.reply_id = r.t("id");
    // The cards hide the chat's message: talking to a task there shows it (update/shows.rs: cards).
    if s.cards { s.chat_open = true; }
}
pub fn move_by(s: &mut State, d: i64) { step(s, d); }
pub fn toggle_archive(s: &mut State) {
    if !s.archive_view {
        s.archive_back = Some(crate::board::state::Back { sel: s.sel.clone(), top: s.top, filter: s.filter.clone(), mode: Some(s.mode), value: s.value() });
        s.archive_view = true; s.filter.clear(); s.mode = crate::board::state::Mode::New; s.input.set_text(""); s.full = false; s.top = 0;
    } else {
        s.archive_view = false;
        if let Some(b) = s.archive_back.take() { s.sel = b.sel; s.top = b.top; s.filter = b.filter; s.mode = b.mode.unwrap_or(crate::board::state::Mode::New); s.input.set_text(&b.value); }
        s.full = false;
    }
    relist(s);
}
pub fn toggle_side(s: &mut State, fx: &mut Vec<Effect>) {
    s.side = !s.side; fx.push(Effect::Save);
    if s.side && s.width < crate::board::view::WIDE { return s.flash(format!("The side panel needs a wider window. {} shows the task full screen.", key_name("panel")), Ink::Yellow); }
    s.flash(if s.side { format!("Side panel on. {} hides it.", key_name("side")) } else { format!("Side panel off. {} shows it.", key_name("side")) }, Ink::Muted);
}
pub fn fold_panel(s: &mut State) { s.full = false; s.editing = None; s.panel_top = 0; relist(s); }
pub fn open_panel(s: &mut State) { if s.current().is_none() && s.job().is_none() && super::pilot::selected(s).is_none() { return s.flash("Select a task first.", Ink::Muted); } s.full = true; s.panel_top = 0; }
pub fn scroll_panel(s: &mut State, by: i64) { let last = s.panel_length.saturating_sub(s.panel_height) as i64; s.panel_top = (s.panel_top as i64 + by).clamp(0, last.max(0)) as usize; }
pub fn free_size(s: &mut State, fx: &mut Vec<Effect>) {
    let by: Vec<i64> = s.held.as_ref().filter(|_| !s.guest).map(|h| h.by.iter().map(|b| b.0).collect()).unwrap_or_default();
    if by.is_empty() { return s.flash("Nothing holds this pane at another size.", Ink::Muted); }
    fx.push(Effect::Run(Job::FreeSize { pids: by }));
}

// ---- several attempts at once ----------------------------------------------------------------------------------------
/// Its attempts as its row has them, borrowed, never copied (none for an archived task).
pub fn tries_of(r: &Obj) -> impl Iterator<Item = &Obj> { r.arr("tries").iter().filter(|_| !r.b("archivedAt")).filter_map(|x| x.as_object()) }
/// Is there still a choice among them: its attempts are under way, or it waits for a pick.
pub fn choosing(_s: &State, r: &Obj) -> bool { tries_of(r).nth(1).is_some() && !r.b("picked") && ["attempts", "pick", "reviewing"].contains(&r.s("stage")) }
/// The selected attempt's letter: the one you moved to, else the reviewer's choice, else the first that passed.
pub fn attempt_sel(s: &State, r: &Obj) -> String {
    if let Some(at) = s.attempt_at.get(r.s("id")) { if tries_of(r).any(|c| c.s("letter") == at) { return at.clone(); } }
    let pick = r.at("comparison").s("pick");
    let mut passed = tries_of(r).filter(|c| standing_of(c, s.now) == "passed").map(|c| c.s("letter"));
    let first = passed.next();
    if first.is_some_and(|l| l == pick) || passed.any(|l| l == pick) { return pick.to_string(); }
    first.or_else(|| tries_of(r).next().map(|c| c.s("letter"))).unwrap_or("").to_string()
}
pub fn attempt_now<'r>(s: &State, r: &'r Obj) -> Option<&'r Obj> { let l = attempt_sel(s, r); tries_of(r).find(|c| c.s("letter") == l) }
pub fn next_attempt(s: &mut State, r: &Obj) {
    let letters: Vec<&str> = tries_of(r).map(|c| c.s("letter")).collect();
    if letters.is_empty() { return; }
    let n = letters.iter().position(|l| *l == attempt_sel(s, r)).unwrap_or(0);
    s.attempt_at.insert(r.t("id"), letters[(n + 1) % letters.len()].to_string());
}
