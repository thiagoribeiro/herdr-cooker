//! The workflows screen's jobs: the same library functions the `workflow` commands call, given the object the person was asked about
//! (a stale one is refused there, where the effect is applied) and, to start one, the workflow and policy they were shown.
use super::job::Done;
use crate::err::Res;
use crate::json::*;
use crate::shown::ink::Ink;
use crate::workflow::{catalog::Origin, control, dagu, decide, runs, start::Asked, target::Target};

/// What a run is after an action: a state that needs a person (or is not known) is said in yellow, the rest is what the screen shows.
fn said(run: &str, v: &Value) -> Done {
    let state = v.s("state").replace('_', " ");
    let needs: Vec<String> = strings(v.at("needs"));
    let more = [needs.join("; "), v.t("engine_stop")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");
    let wants_you = !needs.is_empty() || matches!(v.s("state"), "requires_intervention" | "unknown");
    Done::say(format!("{run}: {state}{}", if more.is_empty() { String::new() } else { format!(" · {more}") }), if wants_you { Ink::Yellow } else { Ink::Muted })
}
pub fn act(run: &str, what: &str, step: &str, round: u32, attempt: u32, seen: &str, words: &str) -> Res<Done> {
    let eng = dagu::engine()?;
    let pin = Target { run: run.into(), step: step.into(), round, attempt, seen: seen.into() };
    let v = match what {
        "approve" => decide::approve(&*eng, run, Some(&pin))?,
        "fix" => decide::fix(&*eng, run, Some(&pin))?,
        "reject" => decide::reject(&*eng, run, Some(&pin))?,
        "push-back" => runs::with_words(words, |f| decide::push_back(&*eng, run, f, Some(&pin)))?,
        "retry" => control::retry(&*eng, run, step, Some(&pin))?,
        "cancel" => control::cancel(run, Some(&*eng))?, // a stop is for the run, whatever it has reached
        other => crate::refuse!("the board does not know the action `{other}`: nothing was done"),
    };
    Ok(said(run, &v))
}
pub fn start(name: &str, from: &str, repo: &str, policy: &str, definition: &str, run: &str, intent: &str) -> Res<Done> {
    let q = Asked { run, name, from: Origin::of(from)?, repo: std::path::Path::new(repo), policy, intent: std::path::Path::new("") };
    let v = runs::start_typed(&*dagu::engine()?, &q, definition, intent)?;
    Ok(Done::say(format!("{run}: {}", v.s("state")), if v.s("state") == "queued" { Ink::Muted } else { Ink::Yellow }))
}
