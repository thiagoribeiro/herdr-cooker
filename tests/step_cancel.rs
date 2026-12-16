//! Cancelling a step: `cancelled` only with proof that its relevant work ended; a child that left its terminal is ended by its token
//! and one tied only to the folder is named and left; nothing is started after a cancel was asked, at any boundary of a launch;
//! what is not proved keeps the unit blocked, and asking again reads again. Time running out ends as `timed_out`, with the same proof.
use crate::common;
use common::step::*;
use common::*;
use serde_json::json;
use std::process::{Child, Command, Stdio};
use sw::exec::launch::claim_launch;
use sw::exec::status::{Cancel, ProofKind, Status};
use sw::json::*;
use sw::step::cancel::{cancel, Cause};
use sw::step::census::{end_census, scan, Census};
use sw::step::{mark, settle, start, window};

fn claim_of(r: &sw::exec::ids::Ref) -> String { now(r).claim.unwrap() }
/// A child of this test that left its terminal (its own session) and carries the step's token.
fn tied(token: &str) -> Child {
    use std::os::unix::process::CommandExt;
    let mut c = Command::new("sleep"); c.arg("60").env(window::ENV, token).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    unsafe { c.pre_exec(|| { libc::setsid(); Ok(()) }); }
    c.spawn().unwrap()
}
/// A child that runs from the unit's folder and holds no token: a stray.
fn stray(dir: &str) -> Child { Command::new("sleep").arg("60").current_dir(dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap() }
fn runs(c: &mut Child) -> bool { c.try_wait().unwrap().is_none() }
#[test]
fn a_cancel_is_confirmed_with_proof_that_its_agent_is_at_rest_and_what_is_tied_to_it_ended() {
    let w = world();
    let u = unit(&w, "u1");
    let (r, id) = working(&w, "a", &u);
    let pane = task(&id).at("link").t("pane");
    let mut child = tied(&claim_of(&r)); // started by the agent, in a session of its own
    pane_status(&w, &pane, "working", false);
    let d = cancel(&r, Cause::Asked).unwrap();
    assert_eq!((d.step.status, d.step.cancel, d.step.free(), d.needs.len()), (Status::Cancelled, Cancel::Confirmed, true, 0), "{:?}", d.needs);
    let p = d.step.proofs.last().unwrap();
    assert_eq!(p.kind, ProofKind::CancelConfirmed);
    assert!(p.source.contains("no agent at work") && p.source.contains("resumed"), "{}", p.source);
    assert!(common::until(|| !runs(&mut child)), "what carried its token was ended");
    // The agent stays at rest in its pane (it can be resumed); nothing of the step goes on, whatever looks again.
    assert!(agent_of(&w, &pane).is_object());
    settle::reconcile(&r).unwrap(); settle::settle(&id);
    assert_eq!((now(&r).status, starts(&w).len()), (Status::Cancelled, 1));
    // The unit is free for the next step, which is not a retry of this one.
    assert!(claim_launch(&planned(&u, "b", &[]).at()).is_ok());
}

#[test]
fn what_is_not_proved_keeps_the_cancel_open_and_the_unit_blocked_until_asked_again_with_proof() {
    let w = world();
    let u = unit(&w, "u1");
    let (r, id) = working(&w, "a", &u);
    let pane = task(&id).at("link").t("pane");
    let mut stranger = stray(&u.worktree); // runs from the unit's folder, tied to nothing: named, never signalled
    pane_status(&w, &pane, "working", false);
    status_at_each_wait(&w, &pane, "working"); // it does not rest when it is interrupted
    let d = cancel(&r, Cause::Asked).unwrap();
    assert_eq!((d.step.status.terminal(), d.step.cancel), (false, Cancel::Unknown), "the agent was still at work and a stranger runs: not proved");
    assert!(d.needs.iter().any(|n| n.contains("sleep")) && d.needs.iter().any(|n| n.contains("is working")), "{:?}", d.needs);
    assert!(runs(&mut stranger), "a process with no tie to the step is never signalled");
    assert!(claim_launch(&planned(&u, "b", &[]).at()).unwrap_err().msg.contains("held"), "the unit stays held");
    // A person ends it and the agent is at rest: the same ask, read again, is confirmed.
    stranger.kill().unwrap(); stranger.wait().unwrap();
    sw::clock::meanwhile(|| ());
    pane_status(&w, &pane, "idle", false);
    let d = cancel(&r, Cause::Asked).unwrap();
    assert_eq!((d.step.status, d.step.cancel), (Status::Cancelled, Cancel::Confirmed), "{:?}", d.needs);
}

#[test]
fn a_pid_that_is_not_the_one_seen_is_never_signalled_and_is_left_named() {
    let _w = world();
    let mut other = tied("not-this-step");
    let c = Census { tied: vec![(other.id() as i32, Some("l1:another-boot:1".into()))], ..Default::default() };
    let ended = end_census(&c);
    assert!(runs(&mut other), "its start does not name this process");
    assert_eq!((ended.ended.len(), ended.left.len()), (1, 0), "the one seen is gone: {ended:?}"); // the pid names another process now
    other.kill().unwrap(); other.wait().unwrap();
}

#[test]
fn nothing_is_started_after_a_cancel_at_any_boundary_of_a_launch() {
    let w = world();
    let u = unit(&w, "u1");
    // Planned: cancelled by the proof that it never started; it is never claimed.
    let s = planned(&u, "a", &[]);
    let d = cancel(&s.at(), Cause::Asked).unwrap();
    assert_eq!((d.step.status, d.step.proofs[0].kind), (Status::Cancelled, ProofKind::NeverStarted));
    assert!(start::start(&w.root, &s.at(), "p").is_err() && rows_of(&s.at()) == 0);
    // After the claim, before the row: the row can no longer be made.
    let s = planned(&u, "b", &[]);
    let c = claim_launch(&s.at()).unwrap();
    assert_eq!(cancel(&s.at(), Cause::Asked).unwrap().step.status, Status::Cancelled);
    assert!(start::make_row(&w.root, &now(&s.at()), &c, "p").is_err() && rows_of(&s.at()) == 0);
    // Row made, not asked for: cancelled, and the row can no longer be asked for.
    let s = planned(&u, "c", &[]);
    let c = claim_launch(&s.at()).unwrap();
    let row = start::make_row(&w.root, &s, &c, "p").unwrap();
    assert_eq!(cancel(&s.at(), Cause::Asked).unwrap().step.status, Status::Cancelled);
    assert!(start::queue(&row).is_err() && pending() == 0);
    // Asked for, its job not run yet: the cancel stops the row; the job, when it runs, starts nothing.
    let s = planned(&u, "d", &[]);
    let id = start(&w, &s.at());
    assert_eq!(pending(), 1);
    let d = cancel(&s.at(), Cause::Asked).unwrap();
    assert_eq!((d.step.status, d.step.cancel), (Status::Cancelled, Cancel::Confirmed), "{:?}", d.needs);
    settle_row(&id);
    assert_eq!((starts(&w).len(), w.state().arr("panes").len(), task(&id).at("link").b("pane")), (0, 0, false));
    // And a person's `delegate` of that row says no.
    assert!(sw::actions::start::delegate(&id, vec![]).is_err());
}

#[test]
fn a_pane_made_and_never_linked_is_found_by_its_token_and_the_cancel_still_needs_it_at_rest() {
    let w = world();
    let u = unit(&w, "u1");
    let (r, id) = working(&w, "a", &u);
    let t = task(&id);
    // The job made the pane and died before it saved the link: the row has an intent and no link.
    sw::store::tasks::update_wait(&id, 1000, |t| { t.put("paneIntent", json!({ "workspace": t.at("link").t("workspace") })); t.put("link", json!({ "socket": t.at("link").t("socket"), "workspace": t.at("link").t("workspace") })); Ok(sw::store::tasks::Change::Write) }).unwrap();
    assert_eq!(scan(&task(&id)).panes, vec![t.at("link").t("pane")], "found by its token alone");
    pane_status(&w, t.at("link").s("pane"), "idle", false);
    let d = cancel(&r, Cause::Asked).unwrap();
    assert_eq!(d.step.status, Status::Cancelled, "{:?}", d.needs);
}

#[test]
fn a_transcript_still_growing_a_job_not_known_to_have_ended_or_a_time_that_ran_out_are_not_a_cancel() {
    let w = world();
    let u = unit(&w, "u1");
    let (r, id) = working(&w, "a", &u);
    let (t, pane) = (task(&id), task(&id).at("link").t("pane"));
    pane_status(&w, &pane, "idle", false);
    // Its transcript grows during the quiet window: someone still writes.
    let log = claude_log(t.s("session"));
    std::fs::create_dir_all(log.parent().unwrap()).unwrap(); std::fs::write(&log, "{}\n").unwrap();
    sw::clock::set(Some(sw::clock::now()));
    let l2 = log.clone();
    sw::clock::meanwhile(move || { use std::io::Write; let mut f = std::fs::OpenOptions::new().append(true).open(&l2).unwrap(); let _ = f.write_all(b"{}\n"); });
    let d = cancel(&r, Cause::Asked).unwrap();
    assert_eq!(d.step.cancel, Cancel::Unknown);
    assert!(d.needs.iter().any(|n| n.contains("transcript")), "{:?}", d.needs);
    // It rests: asked again, with nothing writing, it is confirmed.
    sw::clock::meanwhile(|| ());
    assert_eq!(cancel(&r, Cause::Asked).unwrap().step.status, Status::Cancelled);
}

#[test]
fn a_job_of_the_row_that_cannot_be_told_ended_is_not_a_proof() {
    let w = world();
    let u = unit(&w, "u1");
    let (r, id) = working(&w, "a", &u);
    pane_status(&w, task(&id).at("link").s("pane"), "idle", false);
    let mut job = Command::new("sleep").arg("60").spawn().unwrap();
    // A runner marker whose start is of a kind this system cannot compare with the process under that pid (Life::Unknown): not proved.
    sw::store::tasks::update_wait(&id, 1000, |t| { t.put("runner", json!({ "pid": job.id(), "start": "elsewhere:7" })); Ok(sw::store::tasks::Change::Write) }).unwrap();
    sw::clock::set(Some(sw::clock::now()));
    let d = cancel(&r, Cause::Asked).unwrap();
    assert_eq!((d.step.status.terminal(), d.step.cancel), (false, Cancel::Unknown), "{:?}", d.needs);
    assert!(d.needs.iter().any(|n| n.contains("its job")), "{:?}", d.needs);
    assert!(runs(&mut job), "the process under that pid was never signalled");
    job.kill().unwrap(); job.wait().unwrap();
}

#[test]
fn the_time_running_out_ends_the_attempt_as_timed_out_with_the_same_proof_and_a_cancel_is_not_a_loss_of_the_wrapper() {
    use sw::step::drive::{tick, wait, Ask, Job};
    let w = world();
    let u = unit(&w, "u1");
    let (r, id) = working(&w, "a", &u);
    let pane = task(&id).at("link").t("pane");
    let job = Job { repo: &w.root, at: r.clone(), prompt: String::new(), timeout_ms: Some(60_000) };
    sw::clock::set(Some(sw::clock::now()));
    assert_eq!(tick(&job).unwrap().step.status, Status::Running, "in time");
    // The wrapper is let go of (SIGINT, a closed terminal) or lost: nothing is written to the step.
    let rev = now(&r).rev;
    assert_eq!(wait(&job, &|| Ask::Detach).unwrap().step.rev, rev);
    // Asked to cancel (SIGTERM): with proof, as `agent cancel`.
    pane_status(&w, &pane, "idle", false);
    let (r2, id2) = working(&w, "b", &unit(&w, "u2"));
    let pane2 = task(&id2).at("link").t("pane");
    pane_status(&w, &pane2, "idle", false);
    let d = wait(&Job { at: r2.clone(), ..job_of(&w, &r2) }, &|| Ask::Cancel).unwrap();
    assert_eq!((d.step.status, d.step.cancel), (Status::Cancelled, Cancel::Confirmed));
    // Time ran out for the first: stopped with proof, `timed_out`, and its unit is free for a next attempt.
    sw::clock::advance(61_000);
    let d = tick(&job).unwrap();
    assert_eq!((d.step.status, d.step.cancel, d.step.free()), (Status::TimedOut, Cancel::Confirmed, true), "{:?}", d.needs);
    assert!(sw::exec::begin::next_attempt(&r).is_ok());
}
fn job_of<'a>(w: &'a World, r: &sw::exec::ids::Ref) -> sw::step::drive::Job<'a> { sw::step::drive::Job { repo: &w.root, at: r.clone(), prompt: String::new(), timeout_ms: None } }

#[test]
fn a_job_asked_for_before_the_cancel_does_not_start_the_agent_again_after_it() {
    let w = world();
    let u = unit(&w, "u1");
    let (r, id) = working(&w, "a", &u);
    let pane = task(&id).at("link").t("pane");
    pane_status(&w, &pane, "working", false);
    assert_eq!(cancel(&r, Cause::Asked).unwrap().step.status, Status::Cancelled);
    // Its agent ended (the program left its pane) and a restart that was asked for earlier runs now: it starts nothing.
    w.patch(|st| for p in st["panes"].as_array_mut().unwrap() { if p.s("pane_id") == pane { p["agent"] = serde_json::Value::Null; } });
    sw::runner::spawn_runner("restart", &id, &[]);
    settle_row(&id);
    assert_eq!((starts(&w).len(), now(&r).status), (1, Status::Cancelled));
    assert!(sw::actions::start::delegate(&id, vec![]).is_err(), "nor does a person's delegate of that row");
}

#[test]
fn the_time_running_out_ends_a_step_that_is_still_launching_and_a_cancel_asked_stays_asked() {
    use sw::step::drive::{asked, on_signal, tick, Ask, Job};
    let w = world();
    let u = unit(&w, "u1");
    // Its row is queued (the job has not run: a slot, the budget, a pane that never came): launching, and the time runs out.
    let s = planned(&u, "a", &[]);
    let id = start(&w, &s.at());
    let job = Job { repo: &w.root, at: s.at(), prompt: String::new(), timeout_ms: Some(60_000) };
    sw::clock::set(Some(sw::clock::now()));
    assert_eq!(tick(&job).unwrap().step.status, Status::Launching, "in time");
    sw::clock::advance(61_000);
    let d = tick(&job).unwrap();
    assert_eq!((d.step.status, d.step.cancel, d.step.free()), (Status::TimedOut, Cancel::Confirmed, true), "{:?}", d.needs);
    settle_row(&id);
    assert_eq!((starts(&w).len(), task(&id).at("link").b("pane")), (0, false), "its job started nothing after the time ran out");
    // SIGTERM then SIGINT (or a closed terminal): the cancel asked for is not taken back by the letting go.
    for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] { on_signal(sig); } // the handler itself: no signal is installed in the test's process
    assert!(asked() == Ask::Cancel);
}

#[test]
fn when_herdr_cannot_say_what_runs_in_the_pane_nothing_that_carries_the_token_is_ended_and_the_agent_is_kept() {
    let w = world();
    let u = unit(&w, "u1");
    let (r, id) = working(&w, "a", &u);
    pane_status(&w, task(&id).at("link").s("pane"), "idle", false);
    // The agent and its shell carry the token as much as a child does: told apart only by what herdr says runs in the pane.
    let mut carrier = tied(&claim_of(&r));
    w.patch(|s| s["processInfoFails"] = json!(true));
    sw::clock::set(Some(sw::clock::now()));
    let d = cancel(&r, Cause::Asked).unwrap();
    assert_eq!((d.step.status.terminal(), d.step.cancel), (false, Cancel::Unknown), "{:?}", d.needs);
    assert!(d.needs.iter().any(|n| n.contains("herdr does not say what runs")), "{:?}", d.needs);
    assert!(runs(&mut carrier), "nothing was ended: it may be the agent, which stays at rest and can be resumed");
    // And a person's ordinary stop of the row does not end it either.
    let _ = sw::actions::talk::stop(&id);
    assert!(runs(&mut carrier));
    carrier.kill().unwrap(); carrier.wait().unwrap();
}
