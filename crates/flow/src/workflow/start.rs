//! Starting a run: the run's name, policy and every input are decided and kept first (`start.json`, nothing made yet), then four
//! effects, each once and in order, each found again by the run's id after a crash: the snapshot, the contract's run, the unit
//! (worktree and branch, named by the run), the queueing in the engine. Two runs of the same workflow are two names; the same name
//! with other inputs is refused. A partial start is resumed by asking again with the same name, never by absence of a receipt.
use super::catalog::{self, Entry, Origin};
use super::effect::{once, receipt, Eff, Out, Recon};
use super::engine::Engine;
use super::snap::Start;
use super::yaml::Kind;
use crate::err::Res;
use crate::exec::begin::create_run;
use crate::exec::hash::of_bytes;
use crate::exec::policy;
use crate::exec::record::{self, Named, Refs, Unit};
use crate::json::*;
use crate::store::repos::{branch_of, git_out};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub struct Asked<'a> { pub run: &'a str, pub name: &'a str, pub from: Origin, pub repo: &'a Path, pub policy: &'a str, pub intent: &'a Path }
/// A run id for a workflow: short, and safe as part of a branch name.
pub fn run_name_ok(run: &str) -> Res<()> {
    if (1..=40).contains(&run.len()) && run.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') { Ok(()) } else { crate::refuse!("a workflow run id is 1 to 40 of letters, digits, `_` and `-` (it names a branch)") }
}
/// The roles the DAG names are in the policy, and a role that only reads is not the agent of one that writes (an independent review).
fn fit(e: &Entry, p: &policy::Policy) -> Res<()> {
    let mut roles = Vec::new();
    for step in &e.dag.steps {
        if let Kind::Agent(name) = &step.kind {
            if name == "intent" { crate::refuse!("`intent` is not a role name"); }
            roles.push((name, p.role(name)?));
        }
    }
    for (reader, a) in roles.iter().filter(|(_, role)| !role.writes) {
        for (writer, b) in roles.iter().filter(|(_, role)| role.writes) {
            if a.agents.is_empty() || b.agents.is_empty() || a.agents.iter().any(|agent| b.agents.contains(agent)) {
                crate::refuse!("role `{reader}` reviews what `{writer}` writes: the policy must name an agent for each, and not the same one, even as a fallback (`agents`)");
            }
        }
    }
    Ok(())
}
/// The user's `PATH` without the folders whose names a command line does not take safely (the engine's environment is exact).
fn safe_path() -> String { std::env::var("PATH").unwrap_or_default().split(':').filter(|d| super::yaml::safe_env_value(d)).collect::<Vec<_>>().join(":") }
fn env_for(run: &str) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = vec![("COOKER_BIN".into(), crate::store::files::bin().display().to_string()), ("COOKER_RUN".into(), run.into()),
        ("HOME".into(), crate::store::files::user_home().display().to_string()), ("PATH".into(), safe_path()),
        ("HERDR_SOCKET_PATH".into(), crate::herdr::cli::current_socket())];
    v.extend(crate::store::files::board_env());
    v
}
pub fn unit_of(repo: &Path, run: &str) -> Unit {
    let name = repo.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "repo".into());
    Unit { id: "u".into(), branch: format!("cooker/wf-{run}"), worktree: crate::store::files::user_home().join(".herdr").join("worktrees").join(name).join(format!("wf-{run}")).display().to_string() }
}
/// What is decided before anything is made: read again on a replay, and compared with what the first call kept.
fn decide(a: &Asked, e: &Entry, intent: &[u8], kept: Option<&Start>) -> Res<(Start, BTreeMap<String, Vec<u8>>)> {
    let repo = std::fs::canonicalize(a.repo)?;
    let base = match kept { Some(k) => k.base_commit.clone(), None => git_out(&repo, &["rev-parse", "HEAD"])? };
    let env = kept.map(|k| k.env.clone()).unwrap_or_else(|| env_for(a.run));
    let def = e.hash();
    let hash12 = def[7..19].to_string();
    let mut bytes: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    bytes.insert("dag.yaml".into(), e.dag.render(&hash12, &env)?.into_bytes());
    bytes.insert("dag.json".into(), serde_json::to_vec(&e.dag)?);
    bytes.insert("checks.json".into(), e.checks_bytes.clone());
    bytes.insert("intent.md".into(), intent.to_vec());
    for (role, b) in &e.prompts { bytes.insert(format!("prompts/{role}.md"), b.clone()); }
    let files = bytes.iter().map(|(k, b)| (k.clone(), of_bytes(b))).collect();
    let s = Start { schema_version: 1, run: a.run.into(), workflow: a.name.into(), from: a.from.name().into(), repo: repo.display().to_string(), base_commit: base, policy_hash: a.policy.into(),
        unit: unit_of(&repo, a.run), env, definition: def, files };
    Ok((s, bytes))
}
/// The contract's refs of this run: the workflow and the prompts (and the intent) by hash, the policy by hash, the commit.
pub fn refs_of(s: &Start) -> Refs {
    let prompts = s.files.iter().filter(|(k, _)| k.starts_with("prompts/") || *k == "intent.md").map(|(k, h)| Named { name: k.trim_start_matches("prompts/").into(), hash: h.clone() }).collect();
    Refs { workflow: Named { name: s.workflow.clone(), hash: s.definition.clone() }, prompts, policy_hash: s.policy_hash.clone(), base_commit: s.base_commit.clone() }
}
/// Is the unit's place there, as this run made it? (`Happened`), not there at all (`NotHappened`), or something else is (`Unknown`).
fn adopt(repo: &Path, u: &Unit, base: &str) -> Recon {
    let (wt, have) = (Path::new(&u.worktree), git_out(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{}", u.branch)]).is_ok());
    if !wt.exists() && !have { return Recon::NotHappened; }
    let ok = wt.is_dir() && crate::step::start::common_dir(wt).ok() == crate::step::start::common_dir(repo).ok() && branch_of(wt) == u.branch
        && git_out(wt, &["rev-parse", "HEAD"]).is_ok_and(|h| h == base) && git_out(wt, &["status", "--porcelain"]).is_ok_and(|s| s.is_empty());
    if ok { Recon::Happened(json!({ "worktree": u.worktree, "branch": u.branch })) } else { Recon::Unknown(format!("{} or branch {} exists and is not this run's unit at {base} (clean, on its branch): nothing is made over it", u.worktree, u.branch)) }
}
fn make_unit(repo: &Path, u: &Unit, base: &str) -> Eff {
    if let Some(d) = Path::new(&u.worktree).parent() { if let Err(e) = std::fs::create_dir_all(d) { return Eff::NotDone(e.to_string()); } }
    let made = git_out(repo, &["worktree", "add", "-q", "-b", &u.branch, &u.worktree, base]);
    match (adopt(repo, u, base), made) { (Recon::Happened(v), _) => Eff::Done(v), (Recon::NotHappened, Err(e)) => Eff::NotDone(e.msg), (Recon::NotHappened, Ok(_)) => Eff::Unsure("git said it made the worktree, and it is not there".into()), (Recon::Unknown(m), _) => Eff::Unsure(m) }
}
fn phase(run: &str, key: &str, effect: impl FnOnce() -> Eff, rec: impl FnOnce(&Value) -> Recon) -> Res<Out> {
    if crate::exec::cancel::run_cancelled(run) { crate::refuse!("run {run} was asked to stop: it is not started"); }
    once(run, key, &json!({}), effect, rec)
}
/// Starts the run, or finishes the start a crash cut short. The answer says how far it is.
pub fn start(eng: &dyn Engine, a: &Asked) -> Res<Value> {
    run_name_ok(a.run)?;
    let e = catalog::load(a.from, a.repo, a.name)?;
    if !e.trusted(a.repo)? { crate::refuse!("the {} workflow `{}` is not trusted: look at it, then `herdr-cooker workflow trust {} --from repo`", a.from.name(), a.name, a.name); }
    // the policy is the human's, named by the caller: authorized, not revoked, and fit for this workflow
    let p = policy::get(a.policy)?.launchable()?;
    fit(&e, &p)?;
    let intent = std::fs::read(a.intent).map_err(|er| crate::err::Error::refused(format!("{}: {er}", a.intent.display())))?;
    let kept = Start::load(a.run)?;
    let (s, bytes) = decide(a, &e, &intent, kept.as_ref())?;
    let s = match kept {
        Some(k) if k == s => k,
        Some(_) => crate::refuse!("run {} already exists with other inputs (workflow, policy, intent, prompts or checks): use another run id for another run", a.run),
        None => { std::fs::create_dir_all(super::dir(a.run)?)?; s.keep()? }
    };
    let repo = PathBuf::from(&s.repo);
    phase(a.run, "start-snapshot", || match s.write_snapshot(&bytes).and_then(|_| s.verify()) { Ok(_) => Eff::Done(json!(true)), Err(er) => Eff::NotDone(er.msg) },
        |_| if s.verify().is_ok() { Recon::Happened(json!(true)) } else { Recon::NotHappened })?.done()?;
    phase(a.run, "start-run", || match create_run(a.run, refs_of(&s)) { Ok(r) => Eff::Done(json!(r.run_hash)), Err(er) => Eff::NotDone(er.msg) },
        |_| match record::run(a.run) { Ok(Some(r)) => Recon::Happened(json!(r.run_hash)), Ok(None) => Recon::NotHappened, Err(er) => Recon::Unknown(er.msg) })?.done()?;
    phase(a.run, "start-unit", || make_unit(&repo, &s.unit, &s.base_commit), |_| adopt(&repo, &s.unit, &s.base_commit))?.done()?;
    let dag = s.verify()?;
    let queued = phase(a.run, "start-enqueue", || match eng.enqueue(&dag, a.run) { Ok(()) => Eff::Done(json!(true)), Err(er) => Eff::Unsure(er.msg) },
        |_| match eng.status(&dag, a.run) { Ok(Some(_)) => Recon::Happened(json!(true)), Ok(None) => Recon::Unknown("the engine has no such run: it may not have been queued, or the queueing may not be visible yet".into()), Err(er) => Recon::Unknown(er.msg) })?;
    Ok(json!({ "run": a.run, "workflow": a.name, "policy": a.policy, "unit": s.unit, "queued": matches!(queued, Out::Done(_)),
        "state": match &queued { Out::Done(_) => "queued".to_string(), Out::Busy => "starting".to_string(), Out::Unknown(m) | Out::NotDone(m) => format!("unknown: {m}; `workflow settle {} start-enqueue queued|not-queued` says what is true", a.run) } }))
}
/// Has the run been put in the engine's queue (by the receipt), apart from what the engine says?
pub fn queued(run: &str) -> bool { receipt(run, "start-enqueue").ok().flatten().is_some() }
