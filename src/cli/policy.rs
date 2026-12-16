//! `herdr-cooker policy authorize FILE | revoke HASH | show HASH | list`: what the human lets a workflow's roles do (docs/workflow-policy.md).
//! Authorizing keeps the policy under its hash, the only way a run can name it; no agent, reviewer or autopilot turn can run the writing ones
//! (autopilot/allow.rs). Nothing here changes the human's own settings.
use super::flags::Args;
use crate::err::Res;
use crate::exec::policy;
use crate::json::*;
use crate::store::settings::{change::checked, lookup::Scope};

fn describe(h: &str, a: &policy::Authorized) -> Value { json!({ "hash": h, "revoked": a.revoked, "roles": a.policy.roles.keys().collect::<Vec<_>>(), "max_retries": a.policy.max_retries, "max_rounds": a.policy.max_rounds, "max_tokens": a.policy.max_tokens }) }
pub fn command(a: &Args) -> Res<(Value, String)> {
    let arg = |what: &str| a.pos.get(2).cloned().ok_or_else(|| crate::err::Error::refused(format!("policy {} needs {what}", a.pos.get(1).map(String::as_str).unwrap_or(""))));
    match a.pos.get(1).map(String::as_str).unwrap_or("list") {
        "authorize" => {
            let file = arg("a file")?;
            let text = std::fs::read_to_string(&file).map_err(|e| crate::err::Error::refused(format!("{file}: {e}")))?;
            let hash = policy::authorize(&text, |agent| checked(&[("worker.agent".to_string(), json!(agent))], &Scope::you()).map(|_| ()))?;
            Ok((json!({ "hash": hash }), format!("Authorized: {hash}\nA run names it by this hash (`refs.policy_hash`); a policy with other content is another hash and is not authorized.")))
        }
        "revoke" => { let h = arg("a hash")?; policy::revoke(&h)?; Ok((json!({ "hash": h, "revoked": true }), format!("Revoked: {h}. Nothing new starts under it; what runs goes on."))) }
        "show" => { let h = arg("a hash")?; let p = policy::get(&h)?; Ok((serde_json::to_value(&p.policy)?, serde_json::to_string_pretty(&p.policy)?)) }
        "list" => {
            let all = policy::list();
            let said = if all.is_empty() { "No policy is authorized.".to_string() } else { all.iter().map(|(h, p)| format!("{h}{} roles: {}", if p.revoked { " (revoked)" } else { "" }, p.policy.roles.keys().cloned().collect::<Vec<_>>().join(", "))).collect::<Vec<_>>().join("\n") };
            Ok((json!(all.iter().map(|(h, p)| describe(h, p)).collect::<Vec<_>>()), said))
        }
        _ => crate::fail!("policy takes authorize FILE, revoke HASH, show HASH or list"),
    }
}
