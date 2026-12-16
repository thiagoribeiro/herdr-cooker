//! What the execution-contract tests share: a run, steps of a unit, an effect that counts its launches, and a started
//! step. The effect is a counter: nothing starts, nothing sleeps.
use std::cell::Cell;
use std::rc::Rc;
use sw::exec::begin::{begin_step, create_run};
use sw::exec::hash::of_value;
use sw::exec::ids::{Key, Ref};
use sw::exec::launch::{launch, EffectError, Launched};
use sw::exec::record::{Named, Refs, Spec, Step, Unit};

pub fn sha(word: &str) -> String { of_value(&serde_json::json!(word)) }
/// The policy the human authorized for these tests: one writing role, a retry and a round.
pub const POLICY: &str = r#"{"schema_version":1,"roles":{"implementer":{"writes":true,"outputs":["plan.md"]}},"max_retries":1,"max_rounds":2}"#;
pub fn authorize(text: &str) -> String { sw::exec::policy::authorize(text, |_| Ok(())).unwrap() }
pub fn refs() -> Refs { refs_with(&authorize(POLICY)) }
pub fn refs_with(policy_hash: &str) -> Refs {
    Refs { workflow: Named { name: "tdd".into(), hash: sha("workflow") }, prompts: vec![Named { name: "b".into(), hash: sha("pb") }, Named { name: "a".into(), hash: sha("pa") }],
        policy_hash: policy_hash.into(), base_commit: "abc123".into() }
}
pub fn unit(id: &str) -> Unit { Unit { id: id.into(), branch: format!("work/{id}"), worktree: format!("/wt/{id}") } }
pub fn spec(unit_id: &str, writes: bool, outputs: &[&str]) -> Spec {
    Spec { role: "implementer".into(), unit: unit(unit_id), writes, params: serde_json::json!({ "k": 1 }), inputs: vec![], outputs: outputs.iter().map(|s| s.to_string()).collect() }
}
pub fn key(step: &str) -> Key { Key::new("r1", step, 0).unwrap() }
/// The run `r1`, and step `name` planned on `unit` (attempt 1).
pub fn planned(name: &str, unit_id: &str, writes: bool, outputs: &[&str]) -> Step {
    create_run("r1", refs()).unwrap();
    begin_step(&key(name), spec(unit_id, writes, outputs)).unwrap()
}
/// An effect that counts how many times it ran and says its session.
pub struct Effect { pub runs: Rc<Cell<u32>> }
impl Effect {
    pub fn new() -> Effect { Effect { runs: Rc::new(Cell::new(0)) } }
    pub fn ok(&self, session: &'static str) -> impl FnOnce() -> Result<String, EffectError> { let n = self.runs.clone(); move || { n.set(n.get() + 1); Ok(session.into()) } }
    pub fn count(&self) -> u32 { self.runs.get() }
}
/// A step launched to `running`, with its session `s`.
pub fn running(name: &str, unit_id: &str, writes: bool, outputs: &[&str]) -> Ref {
    let r = planned(name, unit_id, writes, outputs).at();
    assert!(matches!(launch(&r, || Ok("s".into())).unwrap(), Launched::Started(_)));
    r
}
