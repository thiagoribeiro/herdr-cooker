//! The names of an execution and where it lives: a run, a step, a push-back iteration and an attempt. A name is
//! checked before it is part of a path, so no id can name a place outside `<data>/exec`.
use crate::err::Res;
use crate::store::files::data_dir;
use std::path::PathBuf;

/// What a step is, apart from its attempt: the identity a repeated request is matched on.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Key { pub run: String, pub step: String, pub iteration: u32 }
/// One attempt of a step. Attempts are numbered from 1, by the Cooker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ref { pub key: Key, pub attempt: u32 }

/// A name of up to 64 of letters, digits, `.`, `_` and `-`, not starting with a dot.
pub fn check(what: &str, name: &str) -> Res<()> {
    let ok = (1..=64).contains(&name.len()) && !name.starts_with('.') && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    if ok { Ok(()) } else { crate::refuse!("{what} `{name}` must be 1 to 64 letters, digits, `.`, `_` or `-`, and not start with a dot") }
}
impl Key {
    pub fn new(run: &str, step: &str, iteration: u32) -> Res<Key> { check("run id", run)?; check("step id", step)?; Ok(Key { run: run.into(), step: step.into(), iteration }) }
    pub fn at(&self, attempt: u32) -> Ref { Ref { key: self.clone(), attempt } }
}
/// The folder of every run's records: the board's own (no step's agent writes it).
pub fn root() -> PathBuf { data_dir().join("exec") }
pub fn run_dir(run: &str) -> PathBuf { root().join(run) }
impl Ref {
    pub fn dir(&self) -> PathBuf { run_dir(&self.key.run).join(&self.key.step).join(format!("{}-{}", self.key.iteration, self.attempt)) }
    pub fn file(&self) -> PathBuf { self.dir().join("step.json") }
    pub fn artifacts(&self) -> PathBuf { self.dir().join("artifacts") }
    pub fn lock(&self) -> String { lock(&self.key.run) }
}
/// The one lock of a run. It is held only to read, change and write a record, never across an effect.
pub fn lock(run: &str) -> String { format!("exec:{run}") }
