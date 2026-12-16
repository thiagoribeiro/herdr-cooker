//! A run's tokens, from the shared ledger and nowhere else. A step's owner is tied to its run in the ledger's own write that
//! reserves (core `budget/ledger.rs` `Tie`), so two launches of a run cannot both be promised the last balance and nothing is
//! counted twice; the run's use is the sum of its owners' observed totals. A total that is missing is unknown, never zero. A
//! call in flight can pass the cap, and nothing bounds by how much (every call in flight may use more than it held, and what a call uses is the
//! program's): there is no hard cap and no numeric bound. What is promised is the holds, which together never pass the cap. Tokens only, never a price.
use super::of_row;
use crate::budget::ledger::{self, Tie};
use crate::json::*;

/// What ties this step's row to its run and the run's cap (None for a row that is no step's).
pub fn tie(t: &Obj) -> Option<Tie> {
    let (s, p, _) = of_row(t)?;
    Some(Tie { run: s.run_id.clone(), at: format!("{}/{}-{}", s.step_id, s.iteration, s.attempt), cap: p.max_tokens })
}
/// The run's tokens as the attempts' owners saw them: `None` while any is unknown (or the ledger cannot be read).
pub fn used(run: &str) -> Option<u64> { ledger::run_used(&crate::budget::status().ok()?, run) }
/// Why a run cannot start more work on its tokens: the cap used up, or a usage unknown. Ok when it can (a balance only reserved by
/// another launch is not this: the ledger, atomically, makes that one wait).
pub fn check(run: &str, cap: Option<u64>) -> Result<(), String> {
    let Some(cap) = cap else { return Ok(()) };
    match used(run) {
        None => Err("the run's usage is unknown for one of its steps: reconcile it (`herdr-cooker budget`)".into()),
        Some(used) if used >= cap => Err(format!("the run's token cap ({cap}) is used up ({used} used)")),
        Some(_) => Ok(()),
    }
}
