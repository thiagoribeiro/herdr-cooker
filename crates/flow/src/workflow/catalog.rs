//! The workflows a person can start: a folder per workflow, `dag.yaml` (the accepted part of Dagu's YAML, yaml.rs), `checks.json`
//! (the argv of each deterministic check) and `prompts/<role>.md`, in the user's own settings folder (global) or in the repo
//! (`.herdr-cooker/workflows/`). The two are listed apart and never merged: which one is meant is said (`--from`), global by
//! default. What is global is the user's own; a repo's is a file a branch can change and the engine runs commands, so it runs only
//! after the human trusted its exact bytes (`workflow trust`), and a changed byte is untrusted again.
use super::yaml::{Dag, Kind};
use crate::err::Res;
use crate::exec::hash::{of_bytes, of_value};
use crate::json::*;
use crate::store::files::{config_dir, load_obj, with_lock, write_json_durable};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin { Global, Repo }
impl Origin {
    pub fn name(self) -> &'static str { match self { Origin::Global => "global", Origin::Repo => "repo" } }
    pub fn of(s: &str) -> Res<Origin> { match s { "global" => Ok(Origin::Global), "repo" => Ok(Origin::Repo), _ => crate::refuse!("--from is `global` or `repo`, not `{s}`") } }
}
/// A workflow as its folder says it, every byte read once.
pub struct Entry {
    pub name: String, pub origin: Origin, pub dir: PathBuf, pub dag: Dag,
    /// `checks.json` as written, and its argv by check name.
    pub checks_bytes: Vec<u8>, pub checks: Vec<(String, Vec<String>)>,
    /// (role, bytes) of each prompt.
    pub prompts: Vec<(String, Vec<u8>)>,
    /// Every file's hash, by path: what trust is given to.
    pub files: String,
}
impl Entry {
    /// The definition's hash: the workflow as the engine and the Cooker will run it (not the author's spelling).
    pub fn hash(&self) -> String { of_value(&json!({ "dag": self.dag.json(), "checks": self.checks.iter().map(|(n, a)| json!([n, a])).collect::<Vec<_>>() })) }
    pub fn trusted(&self, repo: &Path) -> Res<bool> {
        Ok(self.origin == Origin::Global || load_obj(&trust_file())?.is_some_and(|t| t.at("entries").s(&key(repo, &self.name)) == self.files))
    }
}
fn trust_file() -> PathBuf { super::root().join("trust.json") }
fn key(repo: &Path, name: &str) -> String { format!("{}|{name}", std::fs::canonicalize(repo).unwrap_or_else(|_| repo.to_path_buf()).display()) }
pub fn folder(origin: Origin, repo: &Path) -> PathBuf { match origin { Origin::Global => config_dir().join("workflows"), Origin::Repo => repo.join(".herdr-cooker").join("workflows") } }
/// Walk from the selected catalog's trusted root without following links.
fn file(root: &Path, prefix: &str, rel: &str) -> Res<Vec<u8>> {
    use std::io::Read;
    let mut f = crate::exec::safe_open::open(root, &format!("{prefix}/{rel}"))?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes)?;
    Ok(bytes)
}
pub fn load(origin: Origin, repo: &Path, name: &str) -> Res<Entry> {
    crate::exec::ids::check("workflow name", name)?;
    let dir = folder(origin, repo).join(name);
    let config = config_dir();
    let (root, prefix) = match origin {
        Origin::Global => (config.as_path(), format!("workflows/{name}")),
        Origin::Repo => (repo, format!(".herdr-cooker/workflows/{name}")),
    };
    let read = |rel: &str| file(root, &prefix, rel);
    let (mut hashes, mut prompts) = (serde_json::Map::new(), vec![]);
    let dag_bytes = read("dag.yaml")?;
    hashes.insert("dag.yaml".into(), json!(of_bytes(&dag_bytes)));
    let dag = Dag::parse(&String::from_utf8(dag_bytes).map_err(|_| crate::err::Error::refused("dag.yaml is not text"))?)?;
    if dag.name != name { crate::refuse!("dag.yaml names the workflow `{}`, its folder is `{name}`", dag.name); }
    let checks_bytes = read("checks.json")?;
    hashes.insert("checks.json".into(), json!(of_bytes(&checks_bytes)));
    let checks = checks_of(&checks_bytes)?;
    for s in &dag.steps {
        match &s.kind {
            Kind::Check if !checks.iter().any(|c| c.0 == s.name) => crate::refuse!("step `{}` is a check, and checks.json has none by that name", s.name),
            Kind::Agent(role) if !prompts.iter().any(|p: &(String, Vec<u8>)| &p.0 == role) => {
                let b = read(&format!("prompts/{role}.md"))?;
                if b.is_empty() || b.len() > 65536 { crate::refuse!("prompts/{role}.md is empty or over 64 KiB"); }
                hashes.insert(format!("prompts/{role}.md"), json!(of_bytes(&b)));
                prompts.push((role.clone(), b));
            }
            _ => {}
        }
    }
    for (n, _) in &checks { if !dag.steps.iter().any(|s| &s.name == n && s.kind == Kind::Check) { crate::refuse!("checks.json has `{n}`, which no check step uses"); } }
    Ok(Entry { name: name.into(), origin, dir, dag, checks_bytes, checks, prompts, files: of_value(&Value::Object(hashes)) })
}
pub fn checks_of(bytes: &[u8]) -> Res<Vec<(String, Vec<String>)>> {
    let v: Value = serde_json::from_slice(bytes).map_err(|e| crate::err::Error::refused(format!("checks.json: {e}")))?;
    let Some(o) = v.as_object() else { crate::refuse!("checks.json is an object: check name -> argv list") };
    o.iter().map(|(k, a)| {
        let argv: Vec<String> = a.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        if argv.is_empty() || argv.len() != a.as_array().map_or(0, Vec::len) || argv.iter().any(|x| x.is_empty() || x.contains('\0')) { crate::refuse!("check `{k}` is a non-empty list of non-empty texts (an argv, run with no shell)"); }
        Ok((k.clone(), argv))
    }).collect()
}
/// What each place offers, as `(origin, name, why not or its hash and trust)`.
pub fn list(repo: &Path) -> Vec<Value> {
    let mut out = vec![];
    for origin in [Origin::Global, Origin::Repo] {
        let Ok(rd) = std::fs::read_dir(folder(origin, repo)) else { continue };
        let mut names: Vec<String> = rd.flatten().filter_map(|e| e.file_name().into_string().ok()).collect();
        names.sort();
        for n in names {
            out.push(match load(origin, repo, &n) {
                Ok(e) => json!({ "name": n, "from": origin.name(), "hash": e.hash(), "trusted": e.trusted(repo).unwrap_or(false), "steps": e.dag.steps.iter().map(|s| &s.name).collect::<Vec<_>>() }),
                Err(err) => json!({ "name": n, "from": origin.name(), "invalid": err.msg }),
            });
        }
    }
    out
}
/// The human trusts these exact bytes of a repo's workflow (a global one needs none).
pub fn trust(repo: &Path, e: &Entry) -> Res<()> {
    if e.origin == Origin::Global { crate::refuse!("a global workflow is the user's own: nothing to trust"); }
    with_lock("workflow:trust", || {
        let mut t = load_obj(&trust_file())?.unwrap_or_default();
        let mut m = t.at("entries").as_object().cloned().unwrap_or_default();
        m.insert(key(repo, &e.name), json!(e.files));
        t.put("entries", Value::Object(m));
        write_json_durable(&trust_file(), &Value::Object(t))
    })
}
