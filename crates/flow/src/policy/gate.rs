//! The gate: nothing a step approved is taken on trust. `seal` writes what was approved (the fingerprint of the unit after the
//! step, its inputs, its outputs); `check` reads all of it again, so an output replaced, a protected test edited, an input whose
//! producer changed or a manual commit closes it, with the reason. `ready` is what a step needs to start: its inputs come from
//! producers whose gate is open (a producer that asked for changes only feeds a round, its outputs verified) and the unit is as
//! the last approval left it. An input no step of the run publishes is external: held only by its hash.
use super::of_step;
use crate::err::Res;
use crate::exec::begin::steps_of;
use crate::exec::finish::barrier;
use crate::exec::manifest::verify_all;
use crate::exec::policy::{Policy, Role};
use crate::exec::record::{Entry, Step};
use crate::exec::seal::{self, Approval, Print};
use crate::exec::status::{Outcome, Status};
use std::path::Path;

const DEEP: u32 = 64;
fn message(e: crate::err::Error) -> String { e.msg }
/// The producers of an input in the run, or `None` for an external input: a name no step published and no role of the policy makes.
fn producers(all: &[Step], e: &Entry, declared: &[String]) -> Result<Option<Vec<Step>>, String> {
    let named = declared.contains(&e.name) || all.iter().any(|s| s.outputs.iter().any(|o| o.name == e.name));
    if !named { return Ok(None); }
    let mine: Vec<Step> = all.iter().filter(|s| s.outputs.contains(e)).cloned().collect();
    if mine.is_empty() { return Err(format!("input `{}` is not what any step of the run published", e.name)); }
    Ok(Some(mine))
}
fn inputs_open(all: &[Step], inputs: &[Entry], declared: &[String], depth: u32) -> Result<(), String> {
    for e in inputs {
        let Some(from) = producers(all, e, declared)? else { continue };
        let ok = from.iter().any(|p| match (p.status, p.outcome) {
            (Status::Completed, Some(Outcome::Approved)) => check_in(all, p, depth + 1).is_ok(),
            (Status::Completed, Some(Outcome::ChangesRequired)) => verify_all(p).is_ok(),
            _ => false,
        });
        if !ok { return Err(format!("input `{}`: its producer {} is not approved, or its gate is no longer open", e.name, from[0].step_id)); }
    }
    Ok(())
}
fn check_in(all: &[Step], s: &Step, depth: u32) -> Result<Approval, String> {
    if depth > DEEP { return Err("the chain of inputs is too deep".into()); }
    barrier(s)?;
    let a = seal::approval_of(&s.at()).map_err(message)?.ok_or("it has no approval record")?;
    if a.outputs != s.outputs || a.inputs != s.spec.inputs { return Err("its record is no longer what was approved".into()); }
    let (p, _) = of_step(s).map_err(message)?;
    inputs_open(all, &a.inputs, &outputs_of(&p), depth)?;
    if !p.protected.is_empty() {
        let now = seal::protected_of(Path::new(&s.spec.unit.worktree), &p.protected, &s.run_id).map_err(message)?;
        if let Some(why) = seal::changed(&a.print, &Print { protected: now, ..a.print.clone() }) { return Err(why); }
    }
    Ok(a)
}
/// The output names the policy's roles make.
fn outputs_of(p: &Policy) -> Vec<String> { p.roles.values().flat_map(|r| r.outputs.clone()).collect() }
/// Is this step's approval still what it was? Its barrier, its record, its inputs' producers and its protected files, read again.
pub fn check(s: &Step) -> Result<Approval, String> { check_in(&steps_of(&s.run_id).map_err(message)?, s, 0) }
/// The unit as it is now, if it is as the last approval of the unit left it (or nothing was approved yet).
fn unit_state(all: &[Step], s: &Step, p: &Policy) -> Result<Print, String> {
    let now = seal::take(Path::new(&s.spec.unit.worktree), &p.protected, &s.run_id).map_err(message)?;
    let last = all.iter().filter(|o| o.spec.unit.id == s.spec.unit.id && o.status == Status::Completed).filter_map(|o| seal::approval_of(&o.at()).ok().flatten().map(|a| (o, a))).max_by_key(|(_, a)| a.at);
    match last { Some((o, a)) => seal::changed(&a.print, &now).map_or(Ok(now), |why| Err(format!("the unit changed since step {} was approved: {why}", o.step_id))), None => Ok(now) }
}
/// What a step needs before it may start: its inputs open and the unit untouched since the last approval. The unit as it is now.
pub fn ready(s: &Step, p: &Policy) -> Result<Print, String> {
    let all = steps_of(&s.run_id).map_err(message)?;
    inputs_open(&all, &s.spec.inputs, &outputs_of(p), 0)?;
    unit_state(&all, s, p)
}
/// The attempt left the unit as it found it, but for what its role allows: a role that does not write changes nothing; a writing one
/// leaves `HEAD` and the protected files alone (it commits nothing: the board delivers nothing of a step).
pub fn kept(then: &Print, now: &Print, role: &Role) -> Result<(), String> {
    let seen = if role.writes { Print { tree: then.tree.clone(), ..now.clone() } } else { now.clone() };
    seal::changed(then, &seen).map_or(Ok(()), Err)
}
/// Approves an attempt: writes what it left (once: a repeat reads the first).
pub fn seal(s: &Step, now: Print) -> Res<Approval> {
    seal::seal(&s.at(), Approval { schema_version: 1, print: now, inputs: s.spec.inputs.clone(), outputs: s.outputs.clone(), at: crate::clock::now() })
}
