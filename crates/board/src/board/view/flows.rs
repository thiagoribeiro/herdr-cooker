//! The workflows screen, full screen: the row that starts a workflow, every run with its state in words (an unknown or an unproved
//! cancel is never drawn as a success), the steps of the opened run with what blocks them, and under them what the selected attempt
//! is: its model, tokens, cost (`unknown` where the Cooker has no figure), duration, artifacts, its session and its logs (the
//! transcript of the session's row, or why there is none). Drawn only from `Data.flows` and the rows' `snap`: it reads nothing itself.
use crate::board::keys::{key_name, K};
use crate::board::state::State;
use crate::board::theme::Theme;
use crate::board::update::flows::{attempt, lines, offers, picked, run, session, step, Line};
use crate::json::*;
use crate::shown::ink::{Ink, Inked};

/// A run's state in words, and the ink that says how it stands: only `succeeded` is green.
fn state_ink(state: &str) -> (&'static str, Ink) {
    match state {
        "succeeded" => ("✓", Ink::Green),
        "running" | "queued" => ("●", Ink::Yellow),
        "waiting_human" | "needs_you" | "changes_required" => ("?", Ink::Yellow),
        "failed" | "requires_intervention" | "unknown" => ("!", Ink::Red),
        _ => ("○", Ink::Muted), // cancelled, rejected
    }
}
fn dur(ms: i64) -> String { let s = (ms.max(0) + 500) / 1000; if s < 60 { format!("{s}s") } else if s < 3600 { format!("{}m{:02}s", s / 60, s % 60) } else { format!("{}h{:02}m", s / 3600, s % 3600 / 60) } }
fn short(hash: &str) -> String { hash.trim_start_matches("sha256:").chars().take(10).collect() }
fn tokens(a: &Value) -> String { if a.at("usage").is_object() { format!("{} in / {} out", a.at("usage").i("input_tokens"), a.at("usage").i("output_tokens")) } else { "unknown".into() } }
fn row(t: &Theme, line: Inked, on: bool, width: usize) -> Inked { if on { super::list::hl(t, &line, width) } else { line.cut(width) } }
fn start_row(s: &State) -> Inked {
    let (w, pol) = picked(s);
    let mut l = Inked::plain(" ").add(Inked::of("＋ start", Ink::Accent));
    match w {
        None => l = l.add(Inked::of("  no workflow in the catalog", Ink::Muted)),
        Some(w) => {
            let n = w.arr("policies").len();
            l = l.add(Inked::of(format!("  {} ({})", w.s("name"), w.s("from")), Ink::Text));
            l = l.add(Inked::of(match (pol, n) { (Some(p), _) => format!("  · policy {}", short(p)), (None, 0) => "  · no authorized policy fits".into(), (None, n) => format!("  · pick a policy ({n} fit)") }, if pol.is_some() { Ink::Soft } else { Ink::Yellow }));
        }
    }
    l
}
fn run_row(r: &Value, open: bool) -> Inked {
    let (mark, ink) = state_ink(r.s("state"));
    let now = r.arr("steps").iter().find(|x| matches!(x.s("cooker"), "running" | "needs_you" | "failed" | "changes_required") || x.s("engine") == "running").map(|x| x.t("step")).unwrap_or_default();
    Inked::plain(if open { " ▾ " } else { " ▸ " }).add(Inked::of(mark, ink)).add(Inked::of(format!(" {}", r.s("run")), Ink::Text))
        .add(Inked::of(format!("  {}", r.s("workflow")), Ink::Muted)).add(Inked::of(format!("  {}", r.s("state").replace('_', " ")), ink))
        .add(Inked::of(format!(" · round {}{}", r.i("round"), if now.is_empty() { String::new() } else { format!(" · {now}") }), Ink::Muted))
}
fn step_row(r: &Value, st: &Value) -> Inked {
    let word = [st.s("cooker"), st.s("engine")].into_iter().find(|x| !x.is_empty()).unwrap_or("not begun");
    let ink = match word { "approved" | "succeeded" => Ink::Green, "failed" | "unknown" | "inconclusive" => Ink::Red, "running" | "needs_you" | "changes_required" | "waiting" => Ink::Yellow, _ => Ink::Muted };
    let a = r.arr("attempts").iter().filter(|a| a.s("step") == st.s("step") && a.i("round") == r.i("round")).max_by_key(|a| a.i("attempt"));
    let mut l = Inked::plain("     ").add(Inked::of(format!("{:<12}", st.s("step")), Ink::Text)).add(Inked::of(format!(" {}", word.replace('_', " ")), ink));
    if let Some(a) = a { l = l.add(Inked::of(format!(" · attempt {}", a.i("attempt")), Ink::Muted)).add(Inked::of(format!(" · {}", dur(a.i("updated_at") - a.i("created_at"))), Ink::Muted)).add(Inked::of(format!(" · {}", a.s("model")), Ink::Muted)); }
    if let Some(b) = st.so("blocked") { l = l.add(Inked::of(format!(" · {b}"), Ink::Yellow)); }
    l
}
/// Lines said under the list, wrapped to the width and set in by the margin of the detail.
struct Say { out: Vec<Inked>, width: usize }
impl Say {
    fn say(&mut self, text: String, ink: Ink) { let w = self.width.saturating_sub(4).max(10); self.out.extend(Inked::of(text, ink).wrap(w).into_iter().map(|l| Inked::plain("   ").add(l))); }
}
/// What the selected line is: the run's reasons and keys, the step's place in the graph, the attempt's figures, its session and logs.
fn detail(s: &State, width: usize) -> Vec<Inked> {
    let mut o = Say { out: vec![], width };
    let Some(r) = run(s) else {
        match picked(s).0 {
            Some(w) if w.has("invalid") => o.say(format!("{} cannot be started: {}", w.s("name"), w.s("invalid")), Ink::Red),
            Some(w) => {
                o.say(format!("{}: {} · definition {}{}", w.s("name"), w.arr("steps").iter().map(text).collect::<Vec<_>>().join(" → "), short(w.s("hash")), if w.s("from") == "repo" && !w.b("trusted") { " · not trusted: `herdr-cooker workflow trust` first" } else { "" }), Ink::Soft);
                o.say(format!("Type what it should do (its intent) in the box, {} starts it as {}. {} picks the workflow, {} the policy.", key_name("enter"), w.s("run"), key_name("fold"), key_name("filter")), Ink::Muted);
            }
            None => o.say("The catalog has no workflow: put one in `<config>/workflows/NAME/` (dag.yaml, checks.json, prompts/), check it with `herdr-cooker workflow validate NAME`.".into(), Ink::Muted),
        }
        return o.out;
    };
    let state = r.s("state");
    o.say(format!("{} · {} · definition {} · policy {} · unit {}", r.s("run"), state.replace('_', " "), short(r.s("definition")), short(r.s("policy")), r.at("unit").s("branch")), Ink::Soft);
    for (what, why) in [("not known", r.s("why")), ("the engine cannot be asked", r.s("engine_error")), ("the approval cannot be verified", r.s("approval_error"))] { if !why.is_empty() { o.say(format!("{what}: {why}"), Ink::Red); } }
    if state == "requires_intervention" { o.say("A step is not proved ended (or the engine stopped what the Cooker did not ask to stop): a person must end it; nothing is tried again until then.".into(), Ink::Red); }
    if state == "waiting_human" { match r.at("evidence").as_str() { None => o.say("Evidence is open: what was reviewed is what is there now.".into(), Ink::Soft), Some(why) => o.say(format!("Evidence changed or is not open: {why}. Approving is refused; send it back."), Ink::Yellow) } }
    let mut keys: Vec<String> = offers(s).iter().filter(|x| matches!(x.key, K::Yes | K::SendBack | K::Stop)).map(|x| format!("{} {}", crate::board::keys::name(x.key), x.label)).collect();
    if r.arr("actions").iter().any(|a| a.as_str() == Some("push-back")) { keys.insert(1.min(keys.len()), format!("words + {} send back", key_name("enter"))); }
    if !keys.is_empty() { o.say(format!("keys: {}", keys.join(" · ")), Ink::Muted); }
    if let Some(st) = step(s) {
        o.say(format!("{}: {}{}{}", st.s("step"), [st.s("cooker"), st.s("engine")].into_iter().find(|x| !x.is_empty()).unwrap_or("not begun"), if st.arr("depends").is_empty() { String::new() } else { format!(" · after {}", st.arr("depends").iter().map(text).collect::<Vec<_>>().join(", ")) }, st.so("blocked").map_or(String::new(), |b| format!(" · {b}"))), Ink::Soft);
        if st.b("retry") { o.say(format!("{} tries it again as a new attempt (the policy decides if one is allowed)", key_name("yes")), Ink::Muted); }
        if let Some(e) = st.so("error") { o.say(format!("engine: {e}"), if st.s("cooker") == "changes_required" { Ink::Muted } else { Ink::Red }); }
    }
    if let Some(a) = attempt(s) { attempt_lines(s, a, &mut o); }
    o.out
}
fn attempt_lines(s: &State, a: &Value, o: &mut Say) {
    let n = s.flows.as_ref().map_or(0, |f| f.back);
    o.say(format!("attempt {} of {} · round {}{} · {} {}", a.i("attempt"), a.s("step"), a.i("round"), if n > 0 { format!(" · {n} back ({} again for the next)", key_name("nextAttempt")) } else { String::new() }, a.s("status"), a.s("outcome")), Ink::Soft);
    o.say(format!("model {} · tokens {} · cost unknown · {}", a.s("model"), tokens(a), dur(a.i("updated_at") - a.i("created_at"))), Ink::Muted);
    let arts = a.arr("outputs").iter().map(|o| format!("{} {}", o.s("name"), short(o.s("sha")))).collect::<Vec<_>>();
    o.say(format!("artifacts: {}", if arts.is_empty() { "none".to_string() } else { arts.join(", ") }), Ink::Muted);
    match session(s, a) {
        Err(why) => o.say(format!("session and logs unavailable: {why}"), Ink::Yellow),
        Ok(r) => {
            o.say(format!("session {} · {} opens it", a.s("session"), key_name("open")), Ink::Muted);
            let talk = r.at("snap").at("talk");
            if !r.at("snap").is_object() { o.say("logs: reading…".into(), Ink::Muted); }
            else if !talk.b("readable") { o.say(format!("logs: the conversation of {} cannot be read; its screen:", if talk.s("kind").is_empty() { "this program" } else { talk.s("kind") }), Ink::Muted); for l in r.at("snap").s("screen").lines().rev().take(4).collect::<Vec<_>>().into_iter().rev() { o.say(l.to_string(), Ink::Dim); } }
            else if talk.arr("list").is_empty() { o.say("logs: nothing said yet".into(), Ink::Muted); }
            else { let all = talk.arr("list"); for m in &all[all.len().saturating_sub(4)..] { o.say(format!("{}: {}", m.s("who"), crate::text::clean(m.s("text")).chars().take(200).collect::<String>()), Ink::Dim); } }
        }
    }
}

/// The screen as it is said, for the terminal and the web page alike: each line of the list (the start row, a run, a step) as drawn, the
/// note an empty list carries, and the detail under them. The caller marks the selected line.
pub fn parts(s: &State, width: usize) -> (Vec<(Line, Inked)>, Vec<Inked>) {
    let open = s.flows.as_ref().map_or("", |f| f.run.as_str());
    let body = lines(s).into_iter().map(|l| {
        let drawn = if l.0.is_empty() { start_row(s) } else {
            let r = s.data.flows.iter().find(|r| r.s("run") == l.0).cloned().unwrap_or_default();
            if l.1.is_empty() { run_row(&r, l.0 == open) } else { step_row(&r, r.arr("steps").iter().find(|x| x.s("step") == l.1).unwrap_or(&Value::Null)) }
        };
        (l, drawn)
    }).collect();
    (body, detail(s, width))
}
/// What an empty list says under the start row.
pub fn empty_note() -> Inked { Inked::plain("   ").add(Inked::of("No run yet: start one above, or `herdr-cooker workflow start`.", Ink::Muted)) }
pub fn flows_full(s: &State, t: &Theme, width: usize, h: usize) -> Vec<Inked> {
    let here = s.flows.as_ref().map(|f| (f.run.clone(), f.step.clone())).unwrap_or_default();
    let (lines, det) = parts(s, width);
    let mut sel = 0;
    let mut body: Vec<Inked> = lines.into_iter().enumerate().map(|(n, (l, line))| { let on = l == here; if on { sel = n; } row(t, line, on, width) }).collect();
    if s.data.flows.is_empty() { body.insert(1, empty_note()); }
    let det = if det.len() + 4 > h { det.into_iter().take(h.saturating_sub(4)).collect() } else { det };
    let room = h.saturating_sub(det.len() + 2).max(1);
    let top = (sel + 1).saturating_sub(room);
    let mut out = vec![Inked::plain(" ").add(Inked::of(format!("Workflows · {} run{}", s.data.flows.len(), if s.data.flows.len() == 1 { "" } else { "s" }), Ink::Soft)).add(Inked::of(format!(" · {} goes back", key_name("workflows")), Ink::Muted))];
    out.extend(body.into_iter().skip(top).take(room));
    while out.len() < h.saturating_sub(det.len()) { out.push(Inked::new()); }
    out.extend(det);
    out
}
