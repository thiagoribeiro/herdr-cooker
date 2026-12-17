//! The policy of a run: what each role may do (writes, inputs, outputs, tools, time, tokens, agents) and what the run may
//! spend (retries, rounds, tokens, protected paths). A policy is canonical JSON named by its hash. It counts only after the
//! human authorized it (`policy authorize`, which no agent can run): the record is `<data>/policy/<hash>.json`, re-hashed on
//! every read. A run names its policy by hash alone, so nothing a request says can change a model, a limit or a retry.
use super::hash::{hex_of, of_value};
use super::ids::check;
use super::record::Spec;
use crate::err::Res;
use crate::json::*;
use crate::store::files::{data_dir, load_obj, with_lock, write_json_durable};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

pub const SCHEMA: u64 = 1;
fn yes() -> bool { true }
fn is_false(b: &bool) -> bool { !*b }
/// The classes of tools a role may use; a class left `true` is not restricted.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tools { #[serde(default = "yes")] pub read: bool, #[serde(default = "yes")] pub edit: bool, #[serde(default = "yes")] pub shell: bool, #[serde(default = "yes")] pub web: bool, #[serde(default = "yes")] pub mcp: bool }
impl Default for Tools { fn default() -> Tools { Tools { read: true, edit: true, shell: true, web: true, mcp: true } } }
impl Tools {
    /// The classes that are denied, by name.
    pub fn denied(&self) -> Vec<&'static str> { [("read", self.read), ("edit", self.edit), ("shell", self.shell), ("web", self.web), ("mcp", self.mcp)].into_iter().filter(|(_, on)| !on).map(|(n, _)| n).collect() }
}
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Role {
    pub writes: bool,
    #[serde(default)] pub inputs: Vec<String>,
    #[serde(default)] pub outputs: Vec<String>,
    #[serde(default)] pub tools: Tools,
    #[serde(default)] pub timeout_ms: Option<u64>,
    #[serde(default)] pub max_tokens: Option<u64>,
    /// Attempt n runs on `agents[min(n-1, last)]` (a setting's own form, `claude/opus`); none: the human's `worker.agent`.
    #[serde(default)] pub agents: Vec<String>,
}
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub schema_version: u64,
    pub roles: BTreeMap<String, Role>,
    /// Paths of the unit's worktree no step may change (acceptance criteria and their tests): they exist, inside the tree.
    #[serde(default)] pub protected: Vec<String>,
    /// The protected paths must be exactly what the run's base commit holds, at every step's start and at every gate (`exec/at_base.rs`):
    /// for a run whose acceptance criteria and tests are committed before it starts.
    /// Left out of the canonical form when false: a policy authorized before this field existed keeps its hash.
    #[serde(default, skip_serializing_if = "is_false")] pub protected_base: bool,
    #[serde(default)] pub max_retries: u32,
    #[serde(default)] pub max_rounds: u32,
    #[serde(default)] pub max_tokens: Option<u64>,
}
/// The lower of two ceilings, where `None` is no ceiling: a policy and a flag can lower what the human set, never raise it.
pub fn lower(a: Option<u64>, b: Option<u64>) -> Option<u64> { match (a, b) { (Some(a), Some(b)) => Some(a.min(b)), (a, b) => a.or(b) } }
/// A protected path as the worktree's own: relative, only names (no `..`, no `.`, not absolute).
pub fn tree_path(p: &str) -> Res<&Path> {
    let path = Path::new(p);
    if p.is_empty() || !path.components().all(|c| matches!(c, Component::Normal(_))) { crate::refuse!("`{p}` is not a path under the worktree: names only, no `..`, not absolute"); }
    Ok(path)
}
impl Policy {
    pub fn parse(text: &str) -> Res<Policy> {
        let p: Policy = serde_json::from_str(text).map_err(|e| crate::err::Error::refused(format!("not a policy: {e}")))?;
        if p.schema_version != SCHEMA { crate::refuse!("a policy is schema {SCHEMA} (this one says {})", p.schema_version); }
        if p.roles.is_empty() { crate::refuse!("a policy names at least one role"); }
        for (name, r) in &p.roles {
            check("role", name)?;
            for n in r.inputs.iter().chain(&r.outputs) { check("input or output name", n)?; }
            if r.tools.shell && !r.tools.web { crate::refuse!("role {name}: shell without web cannot be enforced (a cut network would cut the agent's own API too); drop `shell` or allow `web`"); }
            if r.tools.mcp && !r.tools.denied().is_empty() { crate::refuse!("role {name}: a class of tools denied with `mcp` allowed cannot be enforced (an MCP server brings tools of every class); set `mcp` false too"); }
            if !r.tools.read && r.tools.shell { crate::refuse!("role {name}: `read` denied with `shell` allowed cannot be enforced (the shell reads every file); drop `shell` or allow `read`"); }
            if r.writes && !r.tools.edit { crate::refuse!("role {name} writes but denies `edit`"); }
            if r.agents.iter().any(|a| a.trim().is_empty()) { crate::refuse!("role {name}: an agent is `program` or `program/model`"); }
        }
        for p in &p.protected { tree_path(p)?; }
        if p.protected_base && p.protected.is_empty() { crate::refuse!("`protected_base` needs `protected` paths"); }
        Ok(p)
    }
    pub fn hash(&self) -> String { of_value(&serde_json::to_value(self).expect("a policy is JSON")) }
    pub fn role(&self, name: &str) -> Res<&Role> { self.roles.get(name).ok_or_else(|| crate::err::Error::refused(format!("the policy has no role `{name}`"))) }
    /// A step asks only what its role allows: the role's writing, its input and output names.
    pub fn check_spec(&self, s: &Spec) -> Res<()> {
        let r = self.role(&s.role)?;
        if s.writes != r.writes { crate::refuse!("role {} {} (the step asks for writes: {})", s.role, if r.writes { "writes" } else { "does not write" }, s.writes); }
        if let Some(e) = s.inputs.iter().find(|e| !r.inputs.contains(&e.name)) { crate::refuse!("role {} takes no input `{}`", s.role, e.name); }
        if let Some(o) = s.outputs.iter().find(|o| !r.outputs.contains(o)) { crate::refuse!("role {} makes no output `{o}`", s.role); }
        Ok(())
    }
}
/// A policy as the human left it.
#[derive(Debug)]
pub struct Authorized { pub policy: Policy, pub hash: String, pub revoked: bool }
impl Authorized {
    /// The policy of a new launch or attempt: not revoked.
    pub fn launchable(self) -> Res<Policy> {
        if self.revoked { crate::refuse!("policy {} was revoked: nothing new starts under it", self.hash); }
        Ok(self.policy)
    }
}
/// The folder of the human's authorizations: the board's own, which no step's agent may write (`policy/fence.rs` mounts it read-only).
pub fn dir() -> PathBuf { data_dir().join("policy") }
fn file(hash: &str) -> Res<PathBuf> { Ok(dir().join(format!("{}.json", hex_of(hash)?))) }
/// The secret only the human's command makes (once, beside the records). A record is valid with a seal made from it, so a file
/// written straight into the folder, or an edit of one (a revoke undone), is not an authorization.
fn key(make: bool) -> Res<Option<String>> {
    let f = dir().join(".key");
    match std::fs::read_to_string(&f) { Ok(k) => return Ok(Some(k.trim().to_string())), Err(_) if f.exists() => return Ok(Some(String::new())), _ => {} } // there, and not to be read: it is hidden
    if !make { return Ok(None); }
    std::fs::create_dir_all(dir())?;
    let k = crate::util::random_hex(32);
    // The first key made is the one that stays, and whoever lost reads it.
    crate::store::files::write_first(&f, k.as_bytes(), Some(0o600))?;
    Ok(std::fs::read_to_string(&f).ok().map(|k| k.trim().to_string()))
}
fn seal(key: &str, hash: &str, authorized_at: i64, revoked_at: i64) -> String { of_value(&json!({ "key": key, "policy": hash, "authorized_at": authorized_at, "revoked_at": revoked_at })) }
fn save(hash: &str, p: &Policy, authorized_at: i64, revoked_at: i64) -> Res<()> {
    let Some(k) = key(true)? else { crate::fail!("no key for the authorizations") };
    write_json_durable(&file(hash)?, &json!({ "policy": serde_json::to_value(p)?, "authorized_at": authorized_at, "revoked_at": revoked_at, "seal": seal(&k, hash, authorized_at, revoked_at) }))
}
/// The policy of this hash, if the human authorized it (revoked or not). Another content under its name, or a record the human's
/// command did not seal, is an error.
pub fn get(hash: &str) -> Res<Authorized> {
    let Some(o) = load_obj(&file(hash)?)? else { crate::refuse!("policy {hash} is not authorized: ask the human to run `herdr-cooker policy authorize <file>`") };
    let policy: Policy = serde_json::from_value(o.at("policy").clone()).map_err(|e| crate::err::Error::refused(format!("policy {hash} cannot be read: {e}")))?;
    if policy.hash() != hash { crate::refuse!("policy {hash} does not hold what its name says: it is not used"); }
    let key = key(false)?;
    if key.as_deref() == Some("") { crate::refuse!("policy {hash}: the authorizations' key is not readable here (a step's agent runs without it): only the human's own commands use policies"); }
    let sealed = key.map(|k| seal(&k, hash, o.i("authorized_at"), o.i("revoked_at")));
    if sealed.as_deref() != Some(o.s("seal")) { crate::refuse!("policy {hash} was not authorized by the human's command (its record is not sealed, or was changed): it is not used"); }
    Ok(Authorized { policy, hash: hash.to_string(), revoked: o.i("revoked_at") > 0 })
}
/// The human's authorization: the policy (checked, its agents by the catalog) is kept under its hash. Again is the same.
pub fn authorize(text: &str, agent_ok: impl Fn(&str) -> Res<()>) -> Res<String> {
    let p = Policy::parse(text)?;
    for a in p.roles.values().flat_map(|r| &r.agents) { agent_ok(a)?; }
    let hash = p.hash();
    with_lock(&format!("policy:{}", hex_of(&hash)?), || {
        if matches!(get(&hash), Ok(a) if !a.revoked) { return Ok(()); }
        save(&hash, &p, crate::clock::now(), 0)
    })?;
    Ok(hash)
}
/// Nothing new starts under this policy from now on (what already runs goes on).
pub fn revoke(hash: &str) -> Res<()> {
    with_lock(&format!("policy:{}", hex_of(hash)?), || {
        let a = get(hash)?;
        let at = load_obj(&file(hash)?)?.map(|o| o.i("authorized_at")).unwrap_or(0);
        save(hash, &a.policy, at, crate::clock::now())
    })
}
/// Every policy the human authorized, by hash.
pub fn list() -> Vec<(String, Authorized)> {
    let mut out: Vec<_> = std::fs::read_dir(dir()).into_iter().flatten().flatten()
        .filter_map(|e| { let n = e.file_name().to_string_lossy().into_owned(); let h = format!("{}{}", super::hash::PREFIX, n.strip_suffix(".json")?); get(&h).ok().map(|a| (h, a)) }).collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}
