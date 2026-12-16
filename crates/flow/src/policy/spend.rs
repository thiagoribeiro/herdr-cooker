//! A run's tokens, from the shared ledger and nowhere else. A step's owner is tied to its run in the ledger's own write that
//! reserves (core `budget/ledger.rs` `Tie`), so two launches of a run cannot both be promised the last balance and nothing is
//! counted twice; the run's use is the sum of its owners' observed totals. A total that is missing is unknown, never zero. A
//! call in flight can pass the cap by up to one `budget.reserve`: there is no hard cap. Tokens only, never a price.
use super::of_row;
use crate::budget::ledger::Tie;
use crate::exec::record::Step;
use crate::json::*;

/// What ties this step's row to its run and the run's cap (None for a row that is no step's).
pub fn tie(t: &Obj) -> Option<Tie> {
    let (s, p, _) = of_row(t)?;
    Some(Tie { run: s.run_id.clone(), at: format!("{}/{}-{}", s.step_id, s.iteration, s.attempt), cap: p.max_tokens })
}
/// Why a run cannot start more work on its tokens, from what the ledger holds now: the cap used up, or a usage unknown. Ok when it can
/// (a balance only reserved by another launch is not this: the ledger makes that one wait).
pub fn check(run: &str, cap: Option<u64>) -> Result<(), String> {
    let Some(cap) = cap else { return Ok(()) };
    let Ok(state) = crate::budget::status() else { return Err("the shared ledger cannot be read".into()) };
    let mine = |o: &&Value| o.at("tie").s("run") == run;
    let owners: Vec<&Value> = state.at("owners").as_object().map(|o| o.values().filter(mine).collect()).unwrap_or_default();
    if owners.iter().any(|o| o.b("uncertain")) { return Err("the run's usage is unknown for one of its steps: reconcile it (`herdr-cooker budget`)".into()); }
    // What is only reserved is the ledger's to grant or make wait, atomically (a launch asks it); what is used is spent for good.
    let used: u64 = owners.iter().map(|o| o.at("last").as_u64().unwrap_or(0)).sum();
    if used >= cap { return Err(format!("the run's token cap ({cap}) is used up ({used} used)")); }
    Ok(())
}
/// The run's tokens as the attempts' owners saw them: `None` while any is unknown.
pub fn used(run: &str) -> Option<u64> {
    let state = crate::budget::status().ok()?;
    let owners: Vec<&Value> = state.at("owners").as_object()?.values().filter(|o| o.at("tie").s("run") == run).collect();
    (!owners.iter().any(|o| o.b("uncertain"))).then(|| owners.iter().map(|o| o.at("last").as_u64().unwrap_or(0)).sum())
}
/// The cap of this step's run, if its policy sets one.
pub fn cap_of(s: &Step) -> Option<u64> { super::of_step(s).ok()?.0.max_tokens }
