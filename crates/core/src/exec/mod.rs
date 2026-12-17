//! The persistent contract of an execution: a run, its steps and their attempts as records on disk, with an operational
//! status apart from the semantic outcome, intent written before any effect, proofs that work has stopped, and manifests
//! of hashed artifacts. No engine and no agent launch here: `launch` is handed the effect. The rules: docs/execution-contract.md.
pub mod at_base;
pub mod begin;
pub mod cancel;
pub mod finish;
pub mod hash;
pub mod ids;
pub mod launch;
pub mod manifest;
pub mod mark;
pub mod policy;
pub mod record;
pub mod safe_open;
pub mod seal;
pub mod status;
