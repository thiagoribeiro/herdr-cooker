//! What the workflow tests share: an engine that answers from a table and counts what it was asked, the minimal workflow in the
//! user's catalog, a policy the human authorized for its two roles, and the steps of a run driven as the engine's wrappers drive them.
use super::step::*;
use super::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use sw::workflow::engine::{Engine, RunView, StepView};

pub const DAG: &str = r#"name: tdd
steps:
  - name: implement
    command: '"$COOKER_BIN" workflow step "$COOKER_RUN" implement --role implement'
  - name: tests
    command: '"$COOKER_BIN" workflow check "$COOKER_RUN" tests'
    depends: [implement]
  - name: review
    command: '"$COOKER_BIN" workflow step "$COOKER_RUN" review --role review'
    depends: [tests]
  - name: human
    id: human
    action: human.task
    depends: [review]
    with:
      prompt: "Approve?"
      push_back:
        rewind_to: implement
  - name: verify
    command: '"$COOKER_BIN" workflow verify "$COOKER_RUN" verify'
    depends: [human]
"#;
/// An engine in a table: what it was asked (`calls`), what it says of each run, and whether it can be asked at all.
#[derive(Default)]
pub struct FakeEngine { pub calls: RefCell<Vec<String>>, pub runs: RefCell<HashMap<String, RunView>>, pub down: Cell<bool>, pub refuse: RefCell<Option<String>>, pub pushbacks: Cell<u32> }
impl FakeEngine {
    pub fn new() -> Rc<FakeEngine> { Rc::new(FakeEngine::default()) }
    pub fn says(&self, run: &str, status: &str, steps: &[(&str, &str)]) {
        self.runs.borrow_mut().insert(run.into(), RunView { status: status.into(), steps: steps.iter().map(|(n, s)| StepView { name: n.to_string(), status: s.to_string(), error: String::new() }).collect() });
    }
    pub fn count(&self, what: &str) -> usize { self.calls.borrow().iter().filter(|c| c.starts_with(what)).count() }
    fn ask(&self, what: String) -> sw::err::Res<()> {
        if self.down.get() { sw::fail!("engine is down"); }
        if let Some(r) = self.refuse.borrow().clone() { sw::fail!("{r}"); }
        self.calls.borrow_mut().push(what); Ok(())
    }
}
impl Engine for FakeEngine {
    fn enqueue(&self, _: &Path, run: &str) -> sw::err::Res<()> { self.ask(format!("enqueue:{run}"))?; self.says(run, "queued", &[]); Ok(()) }
    fn status(&self, _: &Path, run: &str) -> sw::err::Res<Option<RunView>> { if self.down.get() { sw::fail!("engine is down"); } Ok(self.runs.borrow().get(run).cloned()) }
    fn stop(&self, _: &Path, run: &str) -> sw::err::Res<()> { self.ask(format!("stop:{run}"))?; if let Some(r) = self.runs.borrow_mut().get_mut(run) { r.status = "aborted".into(); } Ok(()) }
    fn retry(&self, _: &Path, run: &str, step: &str) -> sw::err::Res<()> { self.ask(format!("retry:{step}"))?; self.says(run, "running", &[]); Ok(()) }
    fn complete(&self, _: &Path, _run: &str, step: &str) -> sw::err::Res<()> { self.ask(format!("complete:{step}")) }
    fn push_back(&self, _: &Path, run: &str, step: &str, expected: u32) -> sw::err::Res<()> {
        if expected != self.pushbacks.get() { sw::fail!("is at push-back iteration {}, not {expected}", self.pushbacks.get()); }
        self.ask(format!("push_back:{step}:{expected}"))?; self.pushbacks.set(expected + 1); self.says(run, "running", &[]); Ok(())
    }
}
pub use std::path::Path;
pub use std::rc::Rc;
/// The catalog entry `tdd` in the user's own folder, as the minimal workflow is shipped.
pub fn catalog(dag: &str) { catalog_in(&sw::workflow::catalog::folder(sw::workflow::catalog::Origin::Global, Path::new("")), "tdd", dag) }
pub fn catalog_in(folder: &Path, name: &str, dag: &str) {
    let d = folder.join(name);
    std::fs::create_dir_all(d.join("prompts")).unwrap();
    std::fs::write(d.join("dag.yaml"), dag).unwrap();
    std::fs::write(d.join("checks.json"), r#"{"tests":["sh","-c","exit 0"]}"#).unwrap();
    for r in ["implement", "review"] { std::fs::write(d.join("prompts").join(format!("{r}.md")), format!("You are the {r} role.\n")).unwrap(); }
}
/// A policy the human authorized for the two roles: one writes, the other reads and is another agent.
pub fn policy(extra: Value) -> String {
    policy_of(json!({
        "implement": { "writes": true, "inputs": ["intent.md", "feedback.md", "review.md", "tests-report.json"], "outputs": ["impl.md"], "agents": ["claude/opus"] },
        "review": { "writes": false, "inputs": ["intent.md", "impl.md", "tests-report.json"], "outputs": ["review.md"], "agents": ["claude/haiku"] } }), { let mut e = json!({ "max_retries": 1, "max_rounds": 2 }); for (k, v) in extra.as_object().into_iter().flatten() { e[k] = v.clone(); } e })
}
pub fn intent(w: &World) -> PathBuf { let f = w.base.join("intent.md"); std::fs::write(&f, "Add a greeting.\n").unwrap(); f }
pub fn asked<'a>(w: &'a World, run: &'a str, policy: &'a str, intent: &'a Path) -> sw::workflow::start::Asked<'a> {
    sw::workflow::start::Asked { run, name: "tdd", from: sw::workflow::catalog::Origin::Global, repo: &w.root, policy, intent }
}
/// A started run `r1` of `tdd`: the engine, the policy and the run's snapshot.
pub struct Wf { pub w: World, pub eng: Rc<FakeEngine>, pub policy: String, pub run: String }
pub fn started(extra: Value) -> Wf { started_checks(extra, r#"{"tests":["sh","-c","exit 0"]}"#) }
/// The same, with the workflow's `checks.json` as given (`@DATA@` is this world's own data folder, never the board's).
pub fn started_checks(extra: Value, checks: &str) -> Wf { start_with(DAG, extra, checks) }
pub fn start_with(dag: &str, extra: Value, checks: &str) -> Wf {
    let w = world();
    let data = sw::store::files::data_dir();
    assert!(data.starts_with(&w.base), "{data:?} is not this world's");
    catalog(dag);
    std::fs::write(sw::workflow::catalog::folder(sw::workflow::catalog::Origin::Global, Path::new("")).join("tdd/checks.json"), checks.replace("@DATA@", &data.display().to_string())).unwrap();
    let eng = FakeEngine::new();
    sw::workflow::dagu::set_fake(Some(eng.clone()));
    let policy = policy(extra);
    let i = intent(&w);
    sw::workflow::start::start(&*eng, &asked(&w, "r1", &policy, &i)).unwrap();
    Wf { w, eng, policy, run: "r1".into() }
}
impl Drop for Wf { fn drop(&mut self) { sw::workflow::dagu::set_fake(None); } }
impl Wf {
    pub fn st(&self) -> sw::workflow::snap::Start { sw::workflow::snap::Start::must(&self.run).unwrap() }
    pub fn unit(&self) -> sw::exec::record::Unit { self.st().unit }
    /// The wrapper of an agent step, once: it follows the step as `agent run` does, the board's jobs running meanwhile.
    pub fn follow(&self, name: &str, role: &str) -> Option<sw::step::cancel::Settled> {
        sw::clock::set(Some(sw::clock::now()));
        sw::clock::meanwhile(|| { sw::runner::drain_jobs(&|job, id, extra| { sw::jobs::run_job(job, id, extra); flush(); }); });
        sw::workflow::step::run(&self.run, name, role, &|| sw::step::drive::Ask::Go).unwrap()
    }
    /// The step made (its record), not launched: what a script needs to answer for.
    pub fn made(&self, name: &str, role: &str) -> sw::exec::record::Step {
        sw::workflow::step::run(&self.run, name, role, &|| sw::step::drive::Ask::Detach).unwrap();
        sw::workflow::step::current(&self.run, name).unwrap().unwrap()
    }
    /// An agent step run to its end: the agent answers with `outcome` and writes `outputs`; the wrapper's exit code.
    pub fn agent(&self, name: &str, role: &str, outcome: &str, outputs: &[(&str, &str)]) -> i32 {
        let s = self.made(name, role);
        self.w.script(json!({ "worker": [answers(&s, outcome, outputs)] }));
        sw::step::report::exit_code(&self.follow(name, role).unwrap().step)
    }
    /// A check's result as its supervisor would leave it, with no process (the real one is `workflow_checks`).
    pub fn checked(&self, name: &str, passed: bool) {
        let round = sw::workflow::rounds::current(&self.run, "implement").unwrap();
        let n = sw::workflow::check::attempt(&self.run, name, round).unwrap();
        let dir = sw::workflow::dir(&self.run).unwrap().join("checks");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{name}-{round}-{n}.report.json")), format!("{{\"passed\":{passed},\"round\":{round}}}")).unwrap();
        let v = json!({ "status": "completed", "outcome": if passed { "approved" } else { "changes_required" } });
        sw::workflow::effect::once(&self.run, &format!("check-{name}-{round}-{n}"), &json!({}), || sw::workflow::effect::Eff::Done(v), |_| sw::workflow::effect::Recon::NotHappened).unwrap().done().unwrap();
    }
    /// The whole round up to the human: implement, tests, review.
    pub fn to_human(&self, review_outcome: &str) {
        assert_eq!(self.agent("implement", "implement", "approved", &[("impl.md", "done\n")]), 0);
        self.eng.says(&self.run, "running", &[]);
        self.checked("tests", true);
        assert_eq!(self.agent("review", "review", review_outcome, &[("review.md", "looks ok\n")]), if review_outcome == "approved" { 0 } else { 10 });
    }
}
