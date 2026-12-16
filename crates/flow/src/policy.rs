//! The policy layer of workflow steps: what the human authorized (sw-core `exec/policy.rs`) applied to step records. It
//! checks a step before it starts (`launch`), fences what the OS can fence (`fence`), seals and re-checks what a gate approved
//! (`gate`), reads the run's tokens (`spend`) and says what may follow an attempt (`decide`). It starts no agent and
//! schedules nothing; only step rows (`step::mark`) reach it. Rules and limits: docs/workflow-policy.md.
pub mod decide;
pub mod fence;
pub mod gate;
pub mod launch;
pub mod spend;

use crate::err::Res;
use crate::exec::policy::{self, Authorized, Policy, Role};
use crate::exec::record::{self, Step};
use crate::json::*;

/// The policy of a step's run as the human left it (readable after a revoke: what runs goes on; a launch asks `launchable`).
pub fn authorized(s: &Step) -> Res<Authorized> {
    let Some(run) = record::run(&s.run_id)? else { crate::refuse!("no run {}", s.run_id) };
    policy::get(&run.refs.policy_hash)
}
/// The policy and role of a step.
pub fn of_step(s: &Step) -> Res<(Policy, Role)> {
    let p = authorized(s)?.policy;
    let r = p.role(&s.spec.role)?.clone();
    Ok((p, r))
}
/// The step, policy and role of a step's row.
pub fn of_row(t: &Obj) -> Option<(Step, Policy, Role)> {
    let s = record::step(&crate::step::mark::of(t)?.at).ok()??;
    let (p, r) = of_step(&s).ok()?;
    Some((s, p, r))
}
