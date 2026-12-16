//! The pinned Dagu, driven through its command line only (never its API, whose authentication is not proved, never `dagu server`,
//! never `dagu restart`). Every call is a program with an argv (no shell) and an environment of its own: the Cooker's home folder and
//! `PATH`, no provider credential. The program is the pinned one, checked by hash and version before each use; the one scheduler
//! it needs (a human step is resumed by it) is started on demand with no listener (`scheduler.port: 0`), by this user, in a session
//! of its own, and found again by its process identity.
use super::engine::{Engine, RetryError, RunView};
use super::pin;
use crate::err::Res;
use crate::exec::hash::{hex_of, of_reader};
use crate::json::*;
use crate::store::files::{data_dir, load_obj, with_lock, write_json};
use crate::store::procid::{life, marker_of, Life};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// What the engine is told of itself: loopback, no update check, no listener of the scheduler's own. Nothing else is configured.
const CONFIG: &str = "host: 127.0.0.1\ncheck_updates: false\nauth:\n  mode: none\nscheduler:\n  port: 0\n";
pub struct Dagu { bin: PathBuf, home: PathBuf }
fn folder() -> PathBuf { super::root().join("engine") }
/// Where the program is expected (`HERDR_COOKER_DAGU` names another place; it is checked the same).
pub fn expected() -> PathBuf { std::env::var("HERDR_COOKER_DAGU").ok().filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| data_dir().join("dagu").join("dagu")) }
/// The pinned program, or why there is none: a file of the pinned hash that says the pinned version.
pub fn check(bin: &Path) -> Res<()> {
    let Some(want) = pin::binary_sha() else { crate::refuse!("no Dagu {} is pinned for {}: workflows need one (docs/workflow-engine.md)", pin::VERSION, pin::platform()) };
    let got = File::open(bin).and_then(|mut file| of_reader(&mut file))
        .map_err(|e| crate::err::Error::refused(format!("Dagu {} is not at {} ({e}); install the release and put the program there (docs/workflow-engine.md)", pin::VERSION, bin.display())))?;
    if hex_of(&got)? != want { crate::refuse!("{} is not the pinned Dagu {} for {} (sha256 {} instead of {want})", bin.display(), pin::VERSION, pin::platform(), &got[7..]); }
    let said = Command::new(bin).arg("version").env_clear().output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    if said != pin::VERSION { crate::refuse!("{} says it is version `{said}`, not {}", bin.display(), pin::VERSION); }
    Ok(())
}
impl Dagu {
    pub fn new() -> Res<Dagu> {
        let (bin, home) = (expected(), folder().join("home"));
        check(&bin)?;
        std::fs::create_dir_all(&home)?;
        if std::fs::read_to_string(home.join("config.yaml")).ok().as_deref() != Some(CONFIG) { std::fs::write(home.join("config.yaml"), CONFIG)?; }
        Ok(Dagu { bin, home })
    }
    fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new(&self.bin);
        c.args(args).env_clear().env("DAGU_HOME", &self.home).env("PATH", std::env::var("PATH").unwrap_or_default()).env("HOME", crate::store::files::user_home());
        c
    }
    fn run(&self, args: &[&str]) -> Res<(bool, String)> {
        let o = self.command(args).stdin(Stdio::null()).output()?;
        Ok((o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)).trim().to_string()))
    }
    fn ok(&self, what: &str, args: &[&str]) -> Res<()> { let (ok, said) = self.run(args)?; if ok { Ok(()) } else { crate::fail!("dagu {what} failed: {}", said.lines().last().unwrap_or("")) } }
    /// The one scheduler, started when none of ours is alive (it is found by its marker, never by a name).
    fn scheduler(&self) -> Res<()> {
        let f = folder().join("scheduler.json");
        with_lock("workflow:engine", || {
            if let Some(m) = load_obj(&f)? { if life(m.at("marker")) != Life::Gone { return Ok(()); } }
            let child = self.spawn_detached(&["scheduler"], &folder().join("scheduler.log"))?;
            let marker = marker_of(child.id() as i64);
            crate::runner::reap(child);
            write_json(&f, &json!({ "marker": marker, "version": pin::VERSION }))
        })
    }
    fn spawn_detached(&self, args: &[&str], log: &Path) -> Res<Child> {
        let out = std::fs::OpenOptions::new().create(true).append(true).open(log)?;
        let mut c = self.command(args);
        c.stdin(Stdio::null()).stdout(out.try_clone()?).stderr(out);
        crate::runner::detach(&mut c);
        Ok(c.spawn()?)
    }
    fn detached_retry(&self, args: &[&str]) -> Result<(), RetryError> {
        let log = folder().join(format!("retry-{}.log", crate::util::uuid()));
        let mut child = self.spawn_detached(args, &log).map_err(|e| RetryError::Refused(e.msg))?;
        let result = retry_answer(&mut child, &log);
        crate::runner::reap(child);
        result
    }
}
/// The pinned CLI logs this acknowledgement after it starts the execution, including retries that later fail a step.
fn retry_started(log: &mut impl BufRead, line: &mut String) -> std::io::Result<bool> {
    while log.read_line(line)? > 0 {
        if !line.ends_with('\n') { break; }
        let started = line.contains(" level=INFO msg=\"DAG run retry started\" ") && line.contains(" attempt-id=");
        line.clear();
        if started { return Ok(true); }
    }
    Ok(false)
}
fn retry_answer(child: &mut Child, path: &Path) -> Result<(), RetryError> {
    let uncertain = |e| RetryError::Unknown(format!("could not read dagu retry's answer ({e}); see {}", path.display()));
    let mut log = BufReader::new(File::open(path).map_err(uncertain)?);
    let mut line = String::new();
    loop {
        let exited = child.try_wait().map_err(uncertain)?;
        // Also drain after seeing the exit: a fast attempt may already have started and failed.
        if retry_started(&mut log, &mut line).map_err(uncertain)? { return Ok(()); }
        if let Some(exit) = exited {
            let why = format!("dagu retry exited {exit} without starting an attempt (see {})", path.display());
            return Err(if exit.code().is_some_and(|code| code != 0) { RetryError::Refused(why) } else { RetryError::Unknown(why) });
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
}
fn s(p: &Path) -> &str { p.to_str().unwrap_or("") }
impl Engine for Dagu {
    fn enqueue(&self, dag: &Path, run: &str) -> Res<()> { self.scheduler()?; self.ok("enqueue", &["enqueue", "--run-id", run, s(dag)]) }
    fn status(&self, dag: &Path, run: &str) -> Res<Option<RunView>> {
        let (ok, said) = self.run(&["status", "--format", "json", "--run-id", run, s(dag)])?;
        if !ok { return if said.contains("not found") { Ok(None) } else { crate::fail!("dagu status: {}", said.lines().last().unwrap_or("")) }; }
        serde_json::from_str(&said).map(Some).map_err(|e| crate::err::Error::new(format!("dagu status is not a run: {e}")))
    }
    fn stop(&self, dag: &Path, run: &str) -> Res<()> { self.ok("stop", &["stop", "--run-id", run, s(dag)]) }
    fn retry(&self, dag: &Path, run: &str, step: &str) -> Result<(), RetryError> {
        self.scheduler().map_err(|e| RetryError::Refused(e.msg))?;
        self.detached_retry(&["retry", "--run-id", run, "--step", step, "--downstream", s(dag)])
    }
    fn complete(&self, dag: &Path, run: &str, step: &str) -> Res<()> { self.scheduler()?; self.ok("human-task complete", &["human-task", "complete", "--run-id", run, "--step", step, &name_of(dag)?]) }
    fn push_back(&self, dag: &Path, run: &str, step: &str, expected: u32) -> Res<()> {
        self.scheduler()?;
        let n = expected.to_string();
        self.ok("human-task push-back", &["human-task", "push-back", "--run-id", run, "--step", step, "--expected-iteration", &n, &name_of(dag)?])
    }
}
/// The name the engine knows a rendered DAG by (its first line, `name: "…"`): the human-task commands take it, not the file.
fn name_of(dag: &Path) -> Res<String> {
    let text = std::fs::read_to_string(dag)?;
    text.lines().next().and_then(|l| l.strip_prefix("name: \"")).and_then(|l| l.strip_suffix('"')).map(String::from).ok_or_else(|| crate::err::Error::new(format!("{} does not start with its name", dag.display())))
}
/// An engine that cannot be asked: what `status` reads when there is none, so that the state it prints is `unknown`, never a guess.
pub struct Missing(pub String);
impl Engine for Missing {
    fn enqueue(&self, _: &Path, _: &str) -> Res<()> { crate::fail!("{}", self.0) }
    fn status(&self, _: &Path, _: &str) -> Res<Option<RunView>> { crate::fail!("{}", self.0) }
    fn stop(&self, _: &Path, _: &str) -> Res<()> { crate::fail!("{}", self.0) }
    fn retry(&self, _: &Path, _: &str, _: &str) -> Result<(), RetryError> { Err(RetryError::Refused(self.0.clone())) }
    fn complete(&self, _: &Path, _: &str, _: &str) -> Res<()> { crate::fail!("{}", self.0) }
    fn push_back(&self, _: &Path, _: &str, _: &str, _: u32) -> Res<()> { crate::fail!("{}", self.0) }
}
thread_local! { static FAKE: std::cell::RefCell<Option<std::rc::Rc<dyn Engine>>> = const { std::cell::RefCell::new(None) }; }
/// A test's engine: the one `engine` hands out on this thread until it is taken off.
pub fn set_fake(e: Option<std::rc::Rc<dyn Engine>>) { FAKE.with(|f| *f.borrow_mut() = e); }
/// The engine to use: a test's, else the pinned Dagu (or why there is none).
pub fn engine() -> Res<std::rc::Rc<dyn Engine>> { match FAKE.with(|f| f.borrow().clone()) { Some(e) => Ok(e), None => Ok(std::rc::Rc::new(Dagu::new()?)) } }
/// The engine, or one that says why there is none: what `status` reads, so that the state it prints is `unknown`, never a guess.
pub fn engine_or_missing() -> std::rc::Rc<dyn Engine> { match engine() { Ok(d) => d, Err(e) => std::rc::Rc::new(Missing(e.msg)) } }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_programs_a_delayed_retry_refusal_is_never_an_acknowledgement() {
        let log = std::env::temp_dir().join(format!("retry-test-{}.log", crate::util::uuid()));
        let out = File::create(&log).unwrap();
        let mut child = Command::new("sh").args(["-c", "sleep 0.8; exit 1"]).stdout(out).spawn().unwrap();
        let result = retry_answer(&mut child, &log);
        let _ = child.wait();
        std::fs::remove_file(&log).unwrap();
        assert!(matches!(result, Err(RetryError::Refused(_))), "{result:?}");
    }
}
