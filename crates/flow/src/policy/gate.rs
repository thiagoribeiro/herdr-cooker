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
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

const DEEP: u32 = 64;
fn message(e: crate::err::Error) -> String { e.msg }
/// The output names the policy's roles make.
fn outputs_of(p: &Policy) -> Vec<String> { p.roles.values().flat_map(|r| r.outputs.clone()).collect() }
/// One look at a run: its steps, and what was already read in it. A unit's worktree is hashed once however many steps stand on it, and a
/// step's approval is checked once however many steps take its outputs (a diamond of inputs does not read the same thing again).
struct Look { all: Vec<Step>, units: RefCell<HashMap<String, Result<Print, String>>>, steps: RefCell<HashMap<String, Result<Approval, String>>> }
impl Look {
    fn of(run: &str) -> Result<Look, String> { Ok(Look { all: steps_of(run).map_err(message)?, units: Default::default(), steps: Default::default() }) }
    /// The producers of an input in the run, or `None` for an external input: a name no step published and no role of the policy makes.
    fn producers(&self, e: &Entry, declared: &[String]) -> Result<Option<Vec<&Step>>, String> {
        let named = declared.contains(&e.name) || self.all.iter().any(|s| s.outputs.iter().any(|o| o.name == e.name));
        if !named { return Ok(None); }
        let mine: Vec<&Step> = self.all.iter().filter(|s| s.outputs.contains(e)).collect();
        if mine.is_empty() { return Err(format!("input `{}` is not what any step of the run published", e.name)); }
        Ok(Some(mine))
    }
    fn inputs_open(&self, inputs: &[Entry], declared: &[String], depth: u32) -> Result<(), String> {
        for e in inputs {
            let Some(from) = self.producers(e, declared)? else { continue };
            let mut why = String::from("it is not approved");
            let ok = from.iter().any(|p| {
                let open = match (p.status, p.outcome) {
                    (Status::Completed, Some(Outcome::Approved)) => self.check_in(p, depth + 1).map(|_| ()),
                    (Status::Completed, Some(Outcome::ChangesRequired)) => verify_all(p).map_err(message),
                    _ => Err(why.clone()),
                };
                open.map_err(|w| why = w).is_ok()
            });
            if !ok { return Err(format!("input `{}`: its producer {} is closed: {why}", e.name, from[0].step_id)); }
        }
        Ok(())
    }
    fn check_in(&self, s: &Step, depth: u32) -> Result<Approval, String> {
        if depth > DEEP { return Err("the chain of inputs is too deep".into()); }
        let key = format!("{:?}", s.at());
        if let Some(known) = self.steps.borrow().get(&key) { return known.clone(); }
        let done = (|| {
            barrier(s)?;
            let a = seal::approval_of(&s.at()).map_err(message)?.ok_or("it has no approval record")?;
            if a.outputs != s.outputs || a.inputs != s.spec.inputs { return Err("its record is no longer what was approved".into()); }
            let (p, _) = of_step(s).map_err(message)?;
            self.inputs_open(&a.inputs, &outputs_of(&p), depth)?;
            self.unit_state(s, &p)?;
            Ok(a)
        })();
        self.steps.borrow_mut().insert(key, done.clone());
        done
    }
    /// The unit as it is now, if it is as the last approval of the unit left it (or nothing was approved yet).
    fn unit_state(&self, s: &Step, p: &Policy) -> Result<Print, String> {
        if let Some(known) = self.units.borrow().get(&s.spec.unit.id) { return known.clone(); }
        let tree = Path::new(&s.spec.unit.worktree);
        let now = seal::take(tree, &p.protected, &s.run_id).map_err(message).and_then(|n| on_base(&s.run_id, p, tree, &n.protected).map(|_| n));
        let last = self.all.iter().filter(|o| o.spec.unit.id == s.spec.unit.id && o.status == Status::Completed).filter_map(|o| seal::approval_of(&o.at()).ok().flatten().map(|a| (o, a))).max_by_key(|(_, a)| a.at);
        let done = now.and_then(|now| match last { Some((o, a)) => seal::changed(&a.print, &now).map_or(Ok(now), |why| Err(format!("the unit changed since step {} was approved: {why}", o.step_id))), None => Ok(now) });
        self.units.borrow_mut().insert(s.spec.unit.id.clone(), done.clone());
        done
    }
}
/// A policy that says `protected_base` wants the protected files to be exactly the run's base commit's, whenever the unit is looked at
/// (a step starts, a gate is read, a check runs): editing one and putting it back is harmless, an edit that stays is refused.
pub fn on_base(run: &str, p: &Policy, tree: &Path, held: &BTreeMap<String, String>) -> Result<(), String> {
    if !p.protected_base { return Ok(()); }
    let commit = crate::exec::record::run(run).map_err(message)?.ok_or_else(|| format!("run {run} has no record"))?.refs.base_commit;
    crate::exec::at_base::differs(tree, &p.protected, held, &commit).map_err(message)?.map_or(Ok(()), Err)
}
/// Is this step's approval still what it was? Its barrier, its record, its inputs' producers and the unit (tree, `HEAD`, protected files), read again.
pub fn check(s: &Step) -> Result<Approval, String> { Look::of(&s.run_id)?.check_in(s, 0) }
/// What a step needs before it may start: its inputs open and the unit untouched since the last approval. The unit as it is now.
pub fn ready(s: &Step, p: &Policy) -> Result<Print, String> {
    let look = Look::of(&s.run_id)?;
    look.inputs_open(&s.spec.inputs, &outputs_of(p), 0)?;
    look.unit_state(s, p)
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
