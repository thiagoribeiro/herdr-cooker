//! `herdr-cooker agent run|status|cancel`: a step of a run, started, followed and cancelled from the command line, with no
//! board and no engine (docs/agent-cli.md). `run` waits for a result or for a person and prints one JSON object (stdout; the
//! logs are stderr); asked again, or after its wrapper died, it finds the same session. Its own signals are told apart:
//! SIGTERM is a cancel (with proof), SIGINT and SIGHUP only let go of the step, which goes on. The code says how it ended
//! (flow/step/report.rs); 2 is a request that was refused or unreadable, with the step as it was.
use super::flags::Args;
use super::context_folder;
use crate::err::Res;
use crate::exec::ids::Ref;
use crate::json::*;
use crate::step::cancel::{cancel, Cause, Settled};
use crate::step::drive::{asked, wait, watch_signals, Job};
use crate::step::{report, request};
fn step_ref(a: &Args) -> Res<Ref> {
    let need = |k: &str| a.flags.so(k).map(String::from).ok_or_else(|| crate::err::Error::refused(format!("agent {} needs --{k}", a.pos.get(1).map(|s| s.as_str()).unwrap_or(""))));
    // A number that does not read is refused, never taken for "not given": a typo must not reach another attempt.
    let n = |k: &str| a.flags.so(k).map(|v| v.parse::<u32>().map_err(|_| crate::err::Error::refused(format!("--{k} is a whole number, not {v:?}")))).transpose();
    request::find(&need("run")?, &need("step")?, n("iteration")?.unwrap_or(0), n("attempt")?)
}
fn run(a: &Args) -> Res<Settled> {
    let repo = a.flags.so("repo").map(std::path::PathBuf::from).unwrap_or_else(|| crate::store::repos::primary_root(&context_folder()));
    match a.pos.get(1).map(|s| s.as_str()) {
        Some("run") => {
            let Some(file) = a.flags.so("request") else { crate::refuse!("agent run needs --request FILE (docs/agent-cli.md)") };
            let q = request::read(std::path::Path::new(file))?;
            let secs = a.flags.so("timeout").map(|v| v.parse::<i64>().map_err(|_| crate::err::Error::refused("--timeout is a number of seconds"))).transpose()?;
            let at = request::begin(&q)?;
            watch_signals();
            wait(&Job { repo: &repo, at, prompt: q.prompt, timeout_ms: secs.map(|s| s * 1000) }, &asked)
        }
        Some("status") => Ok(Settled { step: crate::exec::record::must(&step_ref(a)?)?, needs: vec![] }),
        Some("cancel") => cancel(&step_ref(a)?, Cause::Asked),
        _ => crate::refuse!("agent takes run, status or cancel (herdr-cooker help)"),
    }
}
/// Prints the step as it ended and says how, in the exit code.
pub fn main(a: &Args) -> i32 {
    match run(a) {
        Ok(d) => { println!("{}", serde_json::to_string_pretty(&report::json(&d)).unwrap_or_default()); report::exit_code(&d.step) }
        Err(e) => { eprintln!("{}", e.msg); 2 }
    }
}
