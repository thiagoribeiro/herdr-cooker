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
use crate::exec::policy::{self, Policy, Role};
use crate::exec::record::{self, Step};
use crate::json::*;

/// The policy and role of a step, as the human authorized them (readable after a revoke: what runs goes on).
pub fn of_step(s: &Step) -> Res<(Policy, Role)> {
    let Some(run) = record::run(&s.run_id)? else { crate::refuse!("no run {}", s.run_id) };
    let p = policy::get(&run.refs.policy_hash)?.policy;
    let r = p.role(&s.spec.role)?.clone();
    Ok((p, r))
}
/// The step, policy and role of a step's row.
pub fn of_row(t: &Obj) -> Option<(Step, Policy, Role)> {
    let s = record::step(&crate::step::mark::of(t)?.at).ok()??;
    let (p, r) = of_step(&s).ok()?;
    Some((s, p, r))
}
