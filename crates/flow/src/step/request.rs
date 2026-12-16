//! The request of `agent run`: one JSON file that says which step it is (run, step, iteration), what the run is made of, what
//! the step asks and its prompt. The contract makes both once: the same request again gives back what exists, another one for
//! the same names is refused (exec/begin.rs).
use crate::err::Res;
use crate::exec::begin::{begin_step, create_run, latest};
use crate::exec::ids::{Key, Ref};
use crate::exec::policy;
use crate::exec::record::{Refs, Spec};
use crate::store::files::load_obj;
use crate::json::*;
use std::path::Path;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request { pub run_id: String, pub step_id: String, #[serde(default)] pub iteration: u32, pub refs: Refs, pub spec: Spec, pub prompt: String }
pub fn read(file: &Path) -> Res<Request> {
    let Some(o) = load_obj(file)? else { crate::fail!("{} is not there", file.display()) };
    serde_json::from_value(Value::Object(o)).map_err(|e| crate::err::Error::refused(format!("{} is not a request: {e}", file.display())))
}
/// The run and the step, made once; the attempt to follow is the latest one. The request names its policy by hash alone: it must be one
/// the human authorized and the step must fit its role, so a request cannot bring its own models, limits or retries. A revoked policy
/// is still followed for a step that exists; it makes no new one.
pub fn begin(q: &Request) -> Res<Ref> {
    let key = Key::new(&q.run_id, &q.step_id, q.iteration)?;
    let p = policy::get(&q.refs.policy_hash)?;
    p.policy.check_spec(&q.spec)?;
    if p.revoked && latest(&key)?.is_none() { crate::refuse!("policy {} was revoked: no new step starts under it", q.refs.policy_hash); }
    create_run(&q.run_id, q.refs.clone())?;
    Ok(begin_step(&key, q.spec.clone())?.at())
}
/// The latest attempt of a step (or the one asked for), as it is on disk.
pub fn find(run: &str, step: &str, iteration: u32, attempt: Option<u32>) -> Res<Ref> {
    let key = Key::new(run, step, iteration)?;
    match attempt { Some(n) => Ok(key.at(n)), None => latest(&key)?.map(|s| s.at()).ok_or_else(|| crate::err::Error::refused(format!("no step {run}/{step} (iteration {iteration})"))) }
}
