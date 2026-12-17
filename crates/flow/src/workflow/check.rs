//! A deterministic check of a workflow (tests, a build): its argv from the snapshot's `checks.json`, run with no shell in the unit's
//! worktree, **inside the fence a step's agent runs in** (the code it runs was written by that agent) with a process namespace that
//! dies with this supervisor. The supervisor is the trusted side: it writes the intent first (an effect claim carrying a token the
//! process gets in its environment), links the process after the spawn, reads its output through pipes and writes the result itself,
//! so test code never writes what the gate reads. A supervisor killed leaves nothing to adopt: the next caller finds the claim with no
//! result, looks for the token (and the link), and only when nothing is left calls the attempt lost: replayed as a failure, never run
//! again by a replay; `workflow retry` makes the next attempt. Where it cannot be proved (no `/proc`, a process still there) it is unknown.
use super::effect::{once, receipt, Eff, Out, Recon};
use super::inputs::Input;
use super::snap::Start;
use crate::err::Res;
use crate::exec::hash::{of_bytes, of_value};
use crate::exec::policy;
use crate::exec::record::Entry;
use crate::exec::seal;
use crate::json::*;
use crate::store::procid::{life, marker_of, Life};
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const ENV: &str = "HERDR_COOKER_CHECK";
const LIMIT_MS: i64 = 30 * 60 * 1000;
const KEEP: u64 = 8 << 20;
/// How a check stands, for the wrapper's exit code (the codes of `agent run`: 0, 10, 1, 43, 44).
#[derive(Debug, PartialEq, Eq)]
pub enum Ran { Approved, ChangesRequired, Failed(String), Unknown(String), Stopped }
impl Ran {
    pub fn code(&self) -> i32 { match self { Ran::Approved => 0, Ran::ChangesRequired => 10, Ran::Failed(_) => 1, Ran::Unknown(_) => 43, Ran::Stopped => 44 } }
}
fn key(name: &str, round: u32, n: u32) -> String { format!("check-{name}-{round}-{n}") }
fn dir(run: &str) -> Res<PathBuf> { Ok(super::dir(run)?.join("checks")) }
fn stem(run: &str, name: &str, round: u32, n: u32) -> Res<PathBuf> { Ok(dir(run)?.join(format!("{name}-{round}-{n}"))) }
/// The attempt a wrapper follows: the latest one a person allowed (`retry`), the first by default.
pub fn attempt(run: &str, name: &str, round: u32) -> Res<u32> {
    let prefix = format!("{name}-{round}-");
    let mut best = 1;
    for e in std::fs::read_dir(dir(run)?).into_iter().flatten().flatten() {
        let f = e.file_name().to_string_lossy().into_owned();
        if let Some(n) = f.strip_prefix(&prefix).and_then(|r| r.strip_suffix(".allowed")).and_then(|n| n.parse::<u32>().ok()) { best = best.max(n); }
    }
    Ok(best)
}
/// The result of an attempt (its receipt), when there is one.
fn result(run: &str, name: &str, round: u32, n: u32) -> Res<Option<Value>> { receipt(run, &key(name, round, n)) }
/// The meaning of a receipt, shared by the wrapper, projection and decisions.
#[derive(PartialEq, Eq)]
enum Verdict { Approved, ChangesRequired, Cancelled, Failed }
impl Verdict {
    fn of(v: &Value) -> Self {
        match (v.s("status"), v.s("outcome")) {
            ("completed", "approved") => Self::Approved,
            ("completed", "changes_required") => Self::ChangesRequired,
            ("cancelled", _) => Self::Cancelled,
            _ => Self::Failed,
        }
    }
    fn word(self) -> &'static str {
        match self {
            Self::Approved => "approved",
            Self::ChangesRequired => "changes_required",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
        }
    }
}
fn ran(v: &Value) -> Ran {
    match Verdict::of(v) {
        Verdict::Approved => Ran::Approved,
        Verdict::ChangesRequired => Ran::ChangesRequired,
        Verdict::Cancelled => Ran::Stopped,
        Verdict::Failed => Ran::Failed(format!("{}: {}", v.s("status"), v.s("why"))),
    }
}
fn latest_verdict(run: &str, name: &str, round: u32) -> Res<Option<Verdict>> {
    Ok(result(run, name, round, attempt(run, name, round)?)?.as_ref().map(Verdict::of))
}
pub fn approved(run: &str, name: &str, round: u32) -> bool {
    matches!(latest_verdict(run, name, round), Ok(Some(Verdict::Approved)))
}
pub fn asked_for_changes(run: &str, name: &str, round: u32) -> Res<bool> {
    Ok(latest_verdict(run, name, round)? == Some(Verdict::ChangesRequired))
}
pub fn word(run: &str, name: &str, round: u32) -> Res<&'static str> {
    let n = attempt(run, name, round)?;
    if let Some(v) = result(run, name, round, n)? { return Ok(Verdict::of(&v).word()); }
    Ok(if super::effect::state(run, &key(name, round, n))?.is_some() { "running" } else { "not_started" })
}
/// The report of the latest attempt, as an input another step reads (held by its hash).
pub fn report(run: &str, name: &str, round: u32) -> Res<Option<Input>> {
    let n = attempt(run, name, round)?;
    let f = stem(run, name, round, n)?.with_extension("report.json");
    let Ok(b) = std::fs::read(&f) else { return Ok(None) };
    Ok(Some(Input { entry: Entry::from_bytes(format!("{name}-report.json"), &b), path: f }))
}
/// What is left that carries this attempt's token (Linux, `/proc`), ended if asked; the link's process too. Empty and `Ok` is the proof.
fn leftover(token: &str, link: &Path) -> Result<(), String> {
    if token.is_empty() { return Err("the check's claim has no process token".into()); }
    let census = || crate::leftovers::procs::with_env_checked(ENV, token);
    let tied = census()?;
    if !tied.is_empty() {
        crate::step::census::end_census(&crate::step::census::Census { tied, ..Default::default() });
        let now = census()?;
        if !now.is_empty() { return Err(format!("{} process(es) still carry its token", now.len())); }
    }
    match std::fs::read(link) {
        Ok(b) => {
            let m: Value = serde_json::from_slice(&b).map_err(|e| format!("the check's process link is unreadable: {e}"))?;
            if m.i("pid") <= 0 || life(&m) != Life::Gone { return Err("its process is not known to be gone".into()); }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("the check's process link is unreadable: {e}")),
    }
    Ok(())
}
fn reconcile_loss(proof: Result<(), String>, why: &str) -> Recon {
    match proof {
        Ok(()) => Recon::Happened(json!({ "schema_version": 1, "status": "lost", "outcome": "inconclusive", "why": why })),
        Err(gap) => Recon::Unknown(gap),
    }
}
/// Runs (or finds) the check `name` of the round the run is in.
pub fn run(st: &Start, name: &str, round: u32, argv: &[String], asked: &dyn Fn() -> bool) -> Res<Ran> {
    let run = st.run.as_str();
    if crate::exec::cancel::run_cancelled(run) { return Ok(Ran::Stopped); }
    let n = attempt(run, name, round)?;
    let (k, tree) = (key(name, round, n), PathBuf::from(&st.unit.worktree));
    if let Some(v) = receipt(run, &k)? { return Ok(ran(&v)); }
    let p = policy::get(&st.policy_hash)?.launchable()?;
    if p.protected_base { crate::policy::gate::on_base(run, &p, &tree, &seal::protected_of(&tree, &p.protected)?).map_err(crate::err::Error::refused)?; }
    if !crate::plan::sandbox::sandbox_ok() { crate::refuse!("{}", crate::policy::fence::no_mount(&format!("{run}/{name}"))); }
    crate::step::start::prepared(std::path::Path::new(&st.repo), &st.unit)?;
    let (token, base) = (crate::util::uuid(), stem(run, name, round, n)?);
    let out = once(run, &k, &json!({ "token": token, "argv": of_value(&json!(argv)) }), || {
        let fence = crate::policy::fence::check(&p, &tree);
        let tool = crate::plan::sandbox::tool().unwrap_or(crate::plan::sandbox::Tool::native());
        let before = match seal::take(&tree, &p.protected, run) { Ok(b) => b, Err(e) => return Eff::NotDone(e.msg) };
        let mut w = tool.wrap(&fence);
        w.extend(argv.iter().cloned());
        let mut c = Command::new(&w[0]);
        c.args(&w[1..]).current_dir(&tree).env_clear().env("PATH", std::env::var("PATH").unwrap_or_default()).env("HOME", crate::store::files::user_home()).env("LC_ALL", "C").env(ENV, &token)
            .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).process_group(0);
        let (started, mut child) = (crate::clock::now(), match c.spawn() { Ok(ch) => ch, Err(e) => return Eff::NotDone(format!("{}: {e}", w[0])) });
        // the link, once the process exists: if we die here the token still finds it
        let _ = std::fs::create_dir_all(dir(run).unwrap_or_default()).and_then(|_| std::fs::write(base.with_extension("link.json"), Value::Object(marker_of(child.id() as i64)).to_string()));
        let reader = |mut s: Box<dyn Read + Send>| std::thread::spawn(move || { let mut b = vec![]; let _ = s.by_ref().take(KEEP).read_to_end(&mut b); let _ = std::io::copy(&mut s, &mut std::io::sink()); b });
        let (so, se) = (reader(Box::new(child.stdout.take().expect("piped"))), reader(Box::new(child.stderr.take().expect("piped"))));
        let mut why = String::new();
        let status = loop {
            if let Ok(Some(s)) = child.try_wait() { break s; }
            let over = crate::clock::now() - started > LIMIT_MS;
            if asked() || crate::exec::cancel::run_cancelled(run) || over {
                why = if over { "its time ran out".into() } else { "it was asked to stop".into() };
                unsafe { libc::killpg(child.id() as i32, libc::SIGKILL); } let _ = child.kill();
                break child.wait().unwrap_or_default();
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        let (so, se) = (so.join().unwrap_or_default(), se.join().unwrap_or_default());
        let after = match seal::take(&tree, &p.protected, run) { Ok(a) => a, Err(e) => return Eff::Unsure(e.msg) };
        let moved = seal::changed(&before, &after);
        let (st_, out_) = if !why.is_empty() { (if why.starts_with("its time") { "failed" } else { "cancelled" }, "inconclusive") } else if let Some(m) = &moved { why = format!("the check changed the unit ({m})"); ("failed", "inconclusive") } else if status.success() { ("completed", "approved") } else { ("completed", "changes_required") };
        let (so_h, se_h) = (of_bytes(&so), of_bytes(&se));
        let _ = std::fs::write(base.with_extension("out"), &so).and_then(|_| std::fs::write(base.with_extension("err"), &se));
        let rep = json!({ "schema_version": 1, "check": name, "round": round, "attempt": n, "argv": argv, "exit": status.code(), "status": st_, "outcome": out_, "why": why, "stdout": { "sha": so_h, "size": so.len() }, "stderr": { "sha": se_h, "size": se.len() }, "tree_before": of_value(&json!(before)), "tree_after": of_value(&json!(after)), "started": started, "ended": crate::clock::now() });
        match std::fs::write(base.with_extension("report.json"), serde_json::to_vec_pretty(&rep).unwrap_or_default()) { Ok(_) => Eff::Done(rep), Err(e) => Eff::Unsure(e.to_string()) }
    }, |d| reconcile_loss(leftover(d.s("token"), &base.with_extension("link.json")), "its supervisor was lost and nothing of it is left"))?;
    Ok(match out { Out::Done(v) => ran(&v), Out::Busy => Ran::Unknown("another process is running this check".into()), Out::NotDone(m) => Ran::Failed(m), Out::Unknown(m) => Ran::Unknown(m) })
}
/// A person allows the next attempt of a check whose last one failed technically or was lost (not one that found the tests failing:
/// that asks for a round). Idempotent; `max_retries` of the policy bounds them.
pub fn allow_next(st: &Start, name: &str, round: u32) -> Res<u32> {
    let run = st.run.as_str();
    let p = policy::get(&st.policy_hash)?.launchable()?;
    let n = attempt(run, name, round)?;
    let result_now = result(run, name, round, n)?;
    // A failed engine call can leave an authorized attempt whose wrapper has not claimed it yet.
    let reserved = n > 1 && result_now.is_none() && super::effect::state(run, &key(name, round, n))?.is_none();
    let (failed, receipt) = if reserved { (n - 1, result(run, name, round, n - 1)?) } else { (n, result_now) };
    match receipt {
        Some(v) if matches!(v.s("status"), "failed" | "lost") => {}
        Some(v) => crate::refuse!("check {name} is {} / {}: that is not a technical failure", v.s("status"), v.s("outcome")),
        None => crate::refuse!("check {name} has no result: nothing to try again"),
    }
    if failed > p.max_retries { crate::refuse!("{failed} attempts are used (max_retries {})", p.max_retries); }
    if reserved { return Ok(n); }
    let f = stem(run, name, round, n + 1)?.with_extension("allowed");
    std::fs::create_dir_all(dir(run)?)?;
    crate::store::files::write_first(&f, b"{}", None)?;
    Ok(n + 1)
}
/// For `workflow cancel`: every check of the run whose supervisor is gone is looked at and ended by its token (the same proof or none).
pub fn reap(run: &str) -> Res<Vec<String>> {
    let mut open = vec![];
    for e in std::fs::read_dir(super::dir(run)?.join("effects")).into_iter().flatten().flatten() {
        let f = e.file_name().to_string_lossy().into_owned();
        let Some(k) = f.strip_suffix(".json").filter(|k| k.starts_with("check-")) else { continue };
        let parts: Vec<&str> = k.rsplitn(3, '-').collect(); // n, round, check-name
        let (Some(n), Some(round), Some(name)) = (parts.first().and_then(|n| n.parse::<u32>().ok()), parts.get(1).and_then(|r| r.parse::<u32>().ok()), parts.get(2).and_then(|x| x.strip_prefix("check-"))) else { continue };
        let key = k.to_string();
        let Some((state, detail)) = super::effect::state(run, &key)? else { continue };
        if state == "done" { continue; }
        let link = stem(run, name, round, n)?.with_extension("link.json");
        match once(run, &key, &detail, || Eff::NotDone("not ours to run".into()), |_| reconcile_loss(leftover(detail.s("token"), &link), "the run was stopped and nothing of it is left"))? {
            Out::Unknown(w) => open.push(format!("check {name}: {w}")), Out::Busy => open.push(format!("check {name} is still running its supervisor")), _ => {}
        }
    }
    Ok(open)
}
/// What the DAG's check step runs: the check of this name in the snapshot, in the round the run is in, once what it depends on is approved.
pub fn wrapper(run: &str, name: &str, asked: &dyn Fn() -> bool) -> Res<Ran> {
    let st = Start::must(run)?;
    st.verify()?;
    if crate::exec::cancel::run_cancelled(run) { return Ok(Ran::Stopped); }
    let dag = super::step::dag_of(&st)?;
    if dag.step(name).map(|s| &s.kind) != Some(&super::yaml::Kind::Check) { crate::refuse!("the workflow has no check step `{name}`"); }
    let round = super::step::round(&st, &dag)?;
    if receipt(run, &key(name, round, attempt(run, name, round)?))?.is_none() { super::step::ready(&st, &dag, name, round)?; }
    let argv = super::catalog::checks_of(&st.read("checks.json")?)?.into_iter().find(|c| c.0 == name).map(|c| c.1).ok_or_else(|| crate::err::Error::refused(format!("checks.json has no `{name}`")))?;
    self::run(&st, name, round, &argv, asked)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incomplete_census_cannot_record_a_lost_check() {
        assert!(matches!(reconcile_loss(Err("unreadable environment".into()), "lost"), Recon::Unknown(_)));
        let Recon::Happened(receipt) = reconcile_loss(Ok(()), "lost") else { panic!("complete proof must finish the check") };
        assert!(matches!(ran(&receipt), Ran::Failed(why) if why.starts_with("lost:")));
    }
}
