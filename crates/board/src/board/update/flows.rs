//! The workflows screen's keys (alt+e): where its cursor stands (the row that starts a workflow, a run, a step of the opened run) and what
//! each key does there. It reads what the loader read (`Data.flows`, the projection of `workflow::runs`), decides nothing about a run
//! itself, and every action asks first, bound to the object it was shown (run, step, round, attempt and what was shown of the
//! evidence): the job gives the library that object back and the library refuses when it is not what is there now.
use super::actions as act;
use super::ask::confirm;
use super::Effect;
use crate::board::job::Job;
use crate::board::keys::{is, key_name, typed, Press, K};
use crate::board::state::{Flows, Rec, State, Valid};
use crate::json::*;
use crate::shown::ink::Ink;

/// A line of the screen: the start row ("", ""), a run (run, ""), or a step of the opened run (run, step).
pub type Line = (String, String);
/// What the loader reads closer: the selected task, the chat's, and the session of the attempt the screen stands on (its logs).
pub fn ids(s: &State) -> Vec<String> {
    let mut v = vec![s.sel.clone(), s.reply_id.clone()];
    v.extend(attempt(s).map(|a| a.t("session")).filter(|x| !x.is_empty()));
    v
}
pub fn lines(s: &State) -> Vec<Line> {
    let open = s.flows.as_ref().map_or("", |f| f.run.as_str());
    let mut out = vec![Line::default()];
    for r in &s.data.flows {
        out.push((r.t("run"), String::new()));
        if r.s("run") == open { out.extend(r.arr("steps").iter().map(|st| (r.t("run"), st.t("step")))); }
    }
    out
}
pub fn run(s: &State) -> Option<&Value> { let f = s.flows.as_ref()?; s.data.flows.iter().find(|r| r.s("run") == f.run) }
pub fn step(s: &State) -> Option<&Value> { let f = s.flows.as_ref()?; run(s)?.arr("steps").iter().find(|x| x.s("step") == f.step) }
/// The attempt the screen stands on: the selected step's, `back` places before its latest (ctrl+n goes back); on a run's own row, its latest.
pub fn attempt(s: &State) -> Option<&Value> {
    let (f, r) = (s.flows.as_ref()?, run(s)?);
    let mut all: Vec<&Value> = r.arr("attempts").iter().filter(|a| f.step.is_empty() || a.s("step") == f.step).collect();
    all.sort_by_key(|a| std::cmp::Reverse((a.i("round"), a.i("attempt"), a.i("updated_at"))));
    all.get(f.back).copied()
}
/// The row of an attempt's session and its logs (`snap`), or why there is none to show.
pub fn session(s: &State, a: &Value) -> Result<Rec, String> {
    if !a.has("session") { return Err(if a.b("late") { "no session is the step's: one was made after its claim lapsed (kept as evidence only)".into() } else { "no session yet: the step has not launched".into() }); }
    s.items.iter().find(|r| r.s("id") == a.s("session")).cloned().ok_or_else(|| format!("its session {} is not on this board's list (gone or on another machine)", a.s("session")))
}
/// The choices to start: the picked workflow, and its policy (the only one that fits, else the one picked).
pub fn picked(s: &State) -> (Option<&Value>, Option<&str>) {
    let (Some(f), Some(list)) = (s.flows.as_ref(), s.data.flow_choices.as_array().filter(|l| !l.is_empty())) else { return (None, None) };
    let w = &list[f.wf % list.len()];
    let pols = w.arr("policies");
    let pol = if pols.len() == 1 { pols.first() } else { f.pol.and_then(|p| pols.get(p)) };
    (Some(w), pol.and_then(|p| p.as_str()))
}
pub fn open(s: &mut State, fx: &mut Vec<Effect>) { s.full = false; s.auto_open = false; s.editing = None; s.flows = Some(Flows::default()); fx.push(Effect::Load); }
pub fn close(s: &mut State) { s.flows = None; }
fn move_by(s: &mut State, by: i64) {
    let all = lines(s);
    let here = s.flows.as_ref().map(|f| (f.run.clone(), f.step.clone())).unwrap_or_default();
    let at = all.iter().position(|l| *l == here).unwrap_or(0) as i64;
    let (run, step) = all[(at + by).clamp(0, all.len() as i64 - 1) as usize].clone();
    if let Some(f) = s.flows.as_mut() { f.run = run; f.step = step; f.back = 0; }
}
/// A flow key's own entry: true when this screen took it. Typed words and the menu, esc and close keys go on to the text box and the board.
pub fn key(s: &mut State, p: &Press, fx: &mut Vec<Effect>) -> bool {
    if s.flows.is_none() { return false; }
    if is(p, K::Enter) { return enter(s); }
    if is(p, K::Menu) || is(p, K::Close) || is(p, K::Back) || !s.value().is_empty() || p.ch.is_some() { return false; }
    let Some(k) = typed(p, |_| true) else { return false };
    match k {
        K::Up => move_by(s, -1), K::Down => move_by(s, 1), K::PageUp => move_by(s, -5), K::PageDown => move_by(s, 5),
        K::Fold | K::Unfold => pick(s, if k == K::Fold { -1 } else { 1 }, false),
        K::Filter => pick(s, 1, true),
        K::NextAttempt => { let n = s.flows.as_ref().map_or(0, |_| attempts_n(s)); if let Some(f) = s.flows.as_mut() { f.back = if n == 0 { 0 } else { (f.back + 1) % n }; } }
        K::Flows => close(s),
        K::Yes => approve_or_retry(s),
        K::SendBack => ask_run(s, "fix", ""),
        K::Stop => ask_run(s, "cancel", ""),
        K::Open => open_session(s, fx),
        _ => s.flash(format!("Not on this screen: {} goes back to the board.", key_name("workflows")), Ink::Muted),
    }
    true
}
/// A tap on the page: the line (run, step) it stands on, or on the start row the workflow and policy it picked (their places in the lists).
pub fn point(s: &mut State, at: Line, wf: Option<usize>, pol: Option<usize>) {
    let n = s.data.flow_choices.as_array().map_or(0, Vec::len);
    if !lines(s).contains(&at) { return; }
    let Some(f) = s.flows.as_mut() else { return };
    if f.run != at.0 || f.step != at.1 { f.back = 0; }
    (f.run, f.step) = at;
    if let Some(w) = wf.filter(|w| *w < n) { if f.wf != w { f.pol = None; } f.wf = w; }
    if pol.is_some() { f.pol = pol; }
}
fn attempts_n(s: &State) -> usize { let f = s.flows.as_ref().unwrap(); run(s).map_or(0, |r| r.arr("attempts").iter().filter(|a| f.step.is_empty() || a.s("step") == f.step).count()) }
/// On the start row: the next or previous workflow, or (`policy`) the next policy that fits it.
fn pick(s: &mut State, by: i64, policy: bool) {
    let n = s.data.flow_choices.as_array().map_or(0, Vec::len);
    let pols = picked(s).0.map_or(0, |w| w.arr("policies").len());
    let Some(f) = s.flows.as_mut().filter(|f| f.run.is_empty() && n > 0) else { return };
    if policy { if pols > 0 { f.pol = Some(f.pol.map_or(0, |p| (p + 1) % pols)); } } else { f.wf = (f.wf as i64 + by).rem_euclid(n as i64) as usize; f.pol = None; }
}
fn nothing(s: &mut State, why: String) { s.flash(why, Ink::Yellow); }
/// {yes}: on a step that failed, try it again; else approve the run that waits for you.
fn approve_or_retry(s: &mut State) {
    if step(s).is_some_and(|x| x.b("retry")) { let name = step(s).map(|x| x.t("step")).unwrap_or_default(); return ask_run(s, "retry", &name); }
    ask_run(s, "approve", "");
}
/// The question for an action on the selected run, bound to the object as it is shown.
fn ask_run(s: &mut State, what: &str, name: &str) { ask_with(s, what, name, String::new()) }
fn ask_with(s: &mut State, what: &str, name: &str, words: String) {
    let Some(v) = run(s).cloned() else { return nothing(s, "Pick a run first.".into()) };
    let id = v.t("run");
    if what != "retry" && !v.arr("actions").iter().any(|a| a.as_str() == Some(what)) {
        let hint = if v.s("state") == "unknown" { format!(" ({})", [v.s("why"), v.s("engine_error")].into_iter().find(|x| !x.is_empty()).unwrap_or("its state is not known")) } else { String::new() };
        return nothing(s, format!("{id} is {}: nothing to {what} now{hint}.", v.s("state").replace('_', " ")));
    }
    let t = v.at("target");
    let attempt = if name.is_empty() { t.i("attempt") } else { step(s).map_or(0, |x| x.i("attempt")) };
    let seen = t.s("seen");
    if seen.is_empty() && what != "cancel" { return nothing(s, format!("{id}: what a decision would be about could not be read now; try again in a moment.")); }
    let (round, short) = (t.i("round"), &seen[..seen.len().min(12)]);
    let (q, detail, danger) = match what {
        "approve" => (format!("Approve {id}, round {round}?"), format!("What was reviewed is what is there now (evidence {short}). The run goes on to its last check; nothing is merged or pushed."), true),
        "fix" => (format!("Send {id} back for another round?"), "A new round of the first step starts, with what the review or the check said.".to_string(), false),
        "push-back" => (format!("Send {id} back with your words?"), words.clone(), false),
        "reject" => (format!("Reject {id}?"), "The run is stopped and kept as rejected.".to_string(), true),
        "retry" => (format!("Try {name} of {id} again?"), if step(s).is_some_and(|x| x.s("cooker") == "needs_you") { format!("The step asked for a person: it is looked at again, as attempt {attempt}, once you settled it ({short}).") } else { format!("A new attempt after attempt {attempt}, if the policy allows it ({short}).") }, false),
        _ => (format!("Cancel {id}?"), "Every step gets a stop and is proved ended; one that is not proved leaves the run needing you.".to_string(), true),
    };
    let job = Job::Flow { run: id, act: what.into(), step: name.into(), round: t.i("round") as u32, attempt: attempt as u32, seen: seen.into(), text: words.clone() };
    let no = (!words.is_empty()).then(|| Job::FlowKeep { text: words });
    s.input.set_text("");
    confirm(s, q, job, Valid::Always, vec![], detail, danger);
    if let Some(a) = s.ask.as_mut() { a.no = no; }
}
fn open_session(s: &mut State, fx: &mut Vec<Effect>) {
    let Some(a) = attempt(s).cloned() else { return nothing(s, "Pick a run, or a step that has run, to open its session.".into()) };
    match session(s, &a) { Ok(r) => act::go_in(s, &r, a.t("session"), fx), Err(why) => nothing(s, why) }
}
/// Enter: on the start row it starts the picked workflow with what is typed as its intent; on a run, what is typed sends it back.
fn enter(s: &mut State) -> bool {
    let words = s.value().trim().to_string();
    if s.flows.as_ref().is_some_and(|f| !f.run.is_empty()) {
        if !words.is_empty() { ask_with(s, "push-back", "", words); }
        return true;
    }
    let (Some(w), pol) = picked(s) else { nothing(s, format!("Nothing to start: no workflow in the catalog ({} lists them).", "herdr-cooker workflow list")); return true };
    let (name, from, def, run) = (w.t("name"), w.t("from"), w.t("hash"), w.t("run"));
    if w.has("invalid") { nothing(s, format!("{name} cannot be started: {}.", w.s("invalid"))); return true; }
    if from == "repo" && !w.b("trusted") { nothing(s, format!("{name} is the repo's and not trusted: look at it, then `herdr-cooker workflow trust {name}`.")); return true; }
    let Some(policy) = pol.map(String::from) else { nothing(s, format!("Pick the policy to start {name} under: {} moves through the ones authorized for it ({}).", key_name("filter"), if w.arr("policies").is_empty() { "none fits: `herdr-cooker policy authorize FILE`".to_string() } else { format!("{} fit", w.arr("policies").len()) })); return true };
    if words.is_empty() { nothing(s, format!("Type what {name} should do (its intent), then {}.", key_name("enter"))); return true; }
    let first = words.lines().next().unwrap_or("").chars().take(60).collect::<String>();
    let job = Job::FlowStart { name: name.clone(), from, repo: s.data.repo_root.clone(), policy: policy.clone(), definition: w.t("files"), run: run.clone(), intent: words.clone() };
    s.input.set_text("");
    confirm(s, format!("Start {name} as {run}?"), job, Valid::Always, vec![], format!("definition {}, policy {} · intent: {first}", &def[..def.len().min(19)], &policy[..policy.len().min(19)]), false);
    if let Some(a) = s.ask.as_mut() { a.no = Some(Job::FlowKeep { text: words }); }
    true
}
/// A key that does something on the line the screen stands on now: its short words (the hint line, the detail's keys) and what it means (the ? menu).
pub struct Offer { pub key: K, pub label: &'static str, pub means: &'static str }
/// The one list of what the keys do here, in the order they are shown: the run's open actions (the library's own, `runs::view`), the step's retry, the session.
pub fn offers(s: &State) -> Vec<Offer> {
    let has = |what: &str| run(s).is_some_and(|r| r.arr("actions").iter().any(|a| a.as_str() == Some(what)));
    let mut v = vec![];
    if step(s).is_some_and(|x| x.b("retry")) { v.push(Offer { key: K::Yes, label: "try this step again", means: "try this step again, as a new attempt if the policy allows it" }); }
    else if has("approve") { v.push(Offer { key: K::Yes, label: "approve", means: "approve the run: what was reviewed is what is there now" }); }
    if has("fix") { v.push(Offer { key: K::SendBack, label: "fix", means: "a round that asked for changes starts the next one" }); }
    if has("cancel") { v.push(Offer { key: K::Stop, label: "cancel", means: "cancel the run: each step is stopped and proved ended" }); }
    if attempt(s).is_some_and(|a| session(s, a).is_ok()) { v.push(Offer { key: K::Open, label: "open its session", means: "go into the session of the selected attempt" }); }
    if attempts_n(s) > 1 { v.push(Offer { key: K::NextAttempt, label: "earlier attempt", means: "the step's earlier attempt, round and again" }); }
    v
}
/// What a key of the board does on this screen (the ? menu's line): None where it does nothing here.
pub fn words(s: &State, k: K) -> Option<String> {
    match k {
        K::Up => Some("move between the start row, the runs and the steps of the opened run".into()),
        K::Fold => Some("on the start row: the previous workflow (the next with the other arrow)".into()),
        K::Filter => Some("on the start row: the next policy that fits the workflow".into()),
        K::Flows => Some("back to the board".into()),
        K::Menu => Some("this menu".into()),
        K::Close => Some("twice: close the board".into()),
        K::Enter => Some("on the start row: start the picked workflow, what you typed is its intent; on a run: send it back with what you typed".into()),
        _ => offers(s).into_iter().find(|o| o.key == k).map(|o| o.means.into()),
    }
}
