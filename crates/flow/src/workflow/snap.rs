//! What a run was started with, kept once and read back checked: `start.json` (the inputs and the hash of every file below) and
//! `snap/` (the rendered DAG, `checks.json`, the intent and the prompts, as bytes). Read-only mode is only a courtesy: every use
//! reads a file and compares its bytes' hash to `start.json`'s before it trusts them, so a file changed by anyone is refused.
use crate::err::Res;
use crate::exec::hash::of_bytes;
use crate::exec::record::Unit;
use crate::store::files::write_first;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Start {
    pub schema_version: u64, pub run: String, pub workflow: String, pub from: String, pub repo: String, pub base_commit: String, pub policy_hash: String,
    pub unit: Unit,
    /// The environment the engine's steps get, as decided once at the start.
    pub env: Vec<(String, String)>,
    /// The hash of the definition (what a run's `refs.workflow` says) and of each snapshot file, by its path under `snap/`.
    pub definition: String, pub files: BTreeMap<String, String>,
}
fn file(run: &str) -> Res<PathBuf> { Ok(super::dir(run)?.join("start.json")) }
pub fn snap(run: &str) -> Res<PathBuf> { Ok(super::dir(run)?.join("snap")) }
impl Start {
    /// Written once, durably; a second writer's is dropped and the one there is read back.
    pub fn keep(&self) -> Res<Start> {
        let f = file(&self.run)?;
        write_first(&f, serde_json::to_string_pretty(self)?.as_bytes(), None)?;
        Self::must(&self.run)?.same_as(self)
    }
    pub(super) fn same_as(self, requested: &Self) -> Res<Self> {
        if &self != requested { crate::refuse!("run {} already exists with other inputs (workflow, policy, intent, prompts or checks): use another run id for another run", self.run); }
        Ok(self)
    }
    pub fn load(run: &str) -> Res<Option<Start>> {
        let f = file(run)?;
        match std::fs::read(&f) {
            Ok(b) => serde_json::from_slice(&b).map(Some).map_err(|e| crate::err::Error::refused(format!("{} is not readable: {e}; nothing was changed", f.display()))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
    pub fn must(run: &str) -> Res<Start> { Start::load(run)?.ok_or_else(|| crate::err::Error::refused(format!("no workflow run {run}"))) }
    /// The snapshot's file, as bytes whose hash is the one the start recorded: anything else is refused.
    pub fn read(&self, rel: &str) -> Res<Vec<u8>> {
        let Some(want) = self.files.get(rel) else { crate::refuse!("run {} has no snapshot file `{rel}`", self.run) };
        let b = std::fs::read(snap(&self.run)?.join(rel)).map_err(|e| crate::err::Error::refused(format!("run {}: snapshot file {rel}: {e}", self.run)))?;
        if &of_bytes(&b) != want { crate::refuse!("run {}: snapshot file {rel} is not what the run started with (its hash changed): nothing is run from it", self.run); }
        Ok(b)
    }
    /// Every file of the snapshot, checked; the engine's DAG file is then safe to hand to the engine.
    pub fn verify(&self) -> Res<PathBuf> { for rel in self.files.keys() { self.read(rel)?; } Ok(snap(&self.run)?.join("dag.yaml")) }
    pub fn write_snapshot(&self, bytes: &BTreeMap<String, Vec<u8>>) -> Res<()> {
        for (rel, b) in bytes {
            if self.files.get(rel) != Some(&of_bytes(b)) { crate::refuse!("snapshot file {rel} is not what the start recorded"); }
            let f = snap(&self.run)?.join(rel);
            if self.read(rel).is_ok() { continue; }
            crate::store::durable::put(&f, b, true)?;
            let _ = std::fs::set_permissions(&f, std::os::unix::fs::PermissionsExt::from_mode(0o444));
        }
        Ok(())
    }
}
