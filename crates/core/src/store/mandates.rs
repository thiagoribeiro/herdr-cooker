//! Mandates: what the human wrote down to let one coordinator decide for the tasks it follows (docs/decisions.md). One
//! file, `mandates.json`, `{ "version": 1, "mandates": [...] }`: each mandate names the coordinator (`co`, its settings
//! key, with the herdr `socket` and `session` it was made in), the tasks (`repo` and the numbers `from` to `to`), the
//! `rights` it gives and its `rev`, which changes when it is revoked. A missing file is no delegation; a file that
//! cannot be read, or is of another version, is an error and never an empty list.
use super::files::{data_dir, load_obj, with_lock_wait, write_json_durable};
use crate::clock::now;
use crate::err::Res;
use crate::json::*;
use std::path::PathBuf;

pub const VERSION: i64 = 1;
/// What a mandate can give: say yes to a plan, say yes to a finished delivery, and send a correction back to the agent.
pub const RIGHTS: [&str; 3] = ["approve_plan", "approve_delivery", "correct"];
fn file() -> PathBuf { data_dir().join("mandates.json") }
fn read() -> Res<Vec<Value>> {
    let Some(o) = load_obj(&file())? else { return Ok(vec![]) };
    if o.i("version") != VERSION || !o.at("mandates").is_array() { crate::fail!("{} is not a mandates file this version reads (version {}). It was left as it is: no mandate counts until it is fixed or removed.", file().display(), o.at("version")); }
    Ok(o.arr("mandates").to_vec())
}
/// Every mandate, revoked ones too.
pub fn load() -> Res<Vec<Obj>> { Ok(read()?.iter().filter_map(|m| m.as_object().cloned()).collect()) }
/// Not revoked.
pub fn active(m: &Obj) -> bool { !m.b("revokedAt") }
/// Does it cover this task (same repo, its number in the range)?
pub fn covers(m: &Obj, t: &Obj) -> bool { active(m) && t.s("repo") == m.s("repo") && (m.i("from")..=m.i("to")).contains(&t.i("n")) }
fn write(list: Vec<Value>) -> Res<()> { write_json_durable(&file(), &json!({ "version": VERSION, "mandates": list })) }
/// Written by the human's command only (cli/mandate.rs). `rights`: some of `RIGHTS`.
pub fn add(co: &str, socket: &str, repo: &str, from: i64, to: i64, rights: &[String]) -> Res<Obj> {
    if repo.is_empty() || from < 1 || to < from { crate::fail!("A mandate names a repo and the task numbers it covers, as repo/48-54 or repo/48."); }
    if rights.is_empty() { crate::fail!("A mandate needs at least one right: {}.", RIGHTS.join(", ")); }
    if let Some(r) = rights.iter().find(|r| !RIGHTS.contains(&r.as_str())) { crate::fail!("Unknown right \"{r}\": a mandate gives {}.", RIGHTS.join(", ")); }
    with_lock_wait("mandates", 5000, || {
        let mut list = read()?;
        let n = list.iter().filter_map(|m| m.s("id").strip_prefix('m').and_then(|x| x.parse::<i64>().ok())).max().unwrap_or(0) + 1;
        let m = obj(json!({ "id": format!("m{n}"), "rev": 1, "co": co, "socket": socket, "session": crate::herdr::cli::session_name(socket), "repo": repo, "from": from, "to": to, "rights": rights, "by": "human", "at": now() }));
        list.push(Value::Object(m.clone()));
        write(list)?;
        Ok(m)
    })
}
/// Revoked for good: its `rev` moves on, so every decision made under the old one stops counting.
pub fn revoke(id: &str) -> Res<Obj> {
    with_lock_wait("mandates", 5000, || {
        let mut list = read()?;
        let Some(m) = list.iter_mut().find(|m| m.s("id") == id) else { crate::fail!("No mandate {id}. See: herdr-cooker mandate list") };
        if m.b("revokedAt") { crate::fail!("Mandate {id} is revoked already."); }
        m["revokedAt"] = json!(now()); m["rev"] = json!(m.i("rev") + 1);
        let out = m.as_object().cloned().unwrap_or_default();
        write(list)?;
        Ok(out)
    })
}
