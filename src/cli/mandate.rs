//! `herdr-cooker mandate …`: what the human delegates to a coordinator (docs/decisions.md). `add [--machine | --project
//! <repo>] --tasks <repo>/<from>[-<to>] --rights <right,…>` writes one, `list` shows them with where each of their
//! decisions stands (and says so when the mandates file cannot be read), `revoke <id>` ends one, `resolve <ref> --closed |
//! --retry` settles a decision whose outcome is not known. Only the human's own turn runs the writing ones (autopilot/allow.rs).
use crate::autopilot::command::target;
use crate::autopilot::record::key_of;
use crate::coordinator::decide_queue as queue;
use crate::err::Res;
use crate::herdr::cli::{current_socket, same_socket};
use crate::json::*;
use crate::store::mandates;

/// `repo/48-54` or `repo/48`: the repo and the numbers.
fn tasks_of(spec: &str) -> Res<(String, i64, i64)> {
    let bad = || crate::err::Error::from(format!("--tasks takes a repo and numbers, as herdr-board/48-54 or herdr-board/48 (got \"{spec}\")."));
    let (repo, nums) = spec.rsplit_once('/').ok_or_else(bad)?;
    let (a, b) = nums.split_once('-').unwrap_or((nums, nums));
    Ok((repo.to_string(), a.trim().parse().map_err(|_| bad())?, b.trim().parse().map_err(|_| bad())?))
}
fn counts(list: &[Value], id: &str) -> String {
    let mine: Vec<&Value> = list.iter().filter(|i| i.at("mandate").s("id") == id).collect();
    ["pending", "queued", "delivered", "acted", "uncertain", "deferred", "consumed", "stale", "failed"].iter().filter_map(|s| { let n = mine.iter().filter(|i| i.s("state") == *s).count(); (n > 0).then(|| format!("{n} {s}")) }).collect::<Vec<_>>().join(", ")
}
fn list() -> Res<(Value, String)> {
    let ms = mandates::load()?;
    let socket = current_socket();
    let mut out = vec![];
    let mut said = vec![];
    for m in ms.iter().filter(|m| same_socket(m.s("socket"), &socket)) {
        let co = crate::autopilot::record::co_of(&socket, m.s("co"));
        let ledger = queue::of(&co);
        let state = if mandates::active(m) { "active".to_string() } else { "revoked".to_string() };
        said.push(format!("{} {state} · {} · {} tasks {}-{} · rights {} · {}", m.s("id"), co.name(), m.s("repo"), m.i("from"), m.i("to"), m.arr("rights").iter().map(text).collect::<Vec<_>>().join(","), { let c = counts(&ledger, m.s("id")); if c.is_empty() { "no decisions yet".into() } else { c } }));
        for i in ledger.iter().filter(|i| i.at("mandate").s("id") == m.s("id") && ["uncertain", "failed", "deferred", "acted"].contains(&i.s("state"))) { said.push(format!("  {} {} {} ({}): {}", i.s("ref"), i.s("task"), i.s("kind"), i.s("state"), i.s("why"))); }
        let mut row = m.clone(); row.put("decisions", ledger.iter().filter(|i| i.at("mandate").s("id") == m.s("id")).cloned().collect::<Vec<_>>());
        out.push(Value::Object(row));
    }
    if said.is_empty() { said.push("No mandates: every decision stays with the human.".into()); }
    Ok((json!(out), said.join("\n")))
}
pub fn command(pos: &[String], flags: &Obj) -> Res<(Value, String)> {
    let socket = current_socket();
    match pos.get(1).map(String::as_str).unwrap_or("list") {
        "list" | "status" => list(),
        "add" => {
            let co = target(flags);
            let (repo, from, to) = tasks_of(&flags.t("tasks"))?;
            let rights: Vec<String> = flags.t("rights").split(',').map(|r| r.trim().to_string()).filter(|r| !r.is_empty()).collect();
            let m = mandates::add(&key_of(&co), &socket, &repo, from, to, &rights)?;
            Ok((json!(m), format!("Mandate {}: the {} may decide {} tasks {}-{} ({}). Revoke it with: herdr-cooker mandate revoke {}", m.s("id"), co.name(), repo, from, to, rights.join(", "), m.s("id"))))
        }
        "revoke" => {
            let id = pos.get(2).cloned().unwrap_or_default();
            let m = mandates::revoke(&id)?;
            Ok((json!(m), format!("Mandate {id} revoked: its decisions stop counting and the tasks stay with the human.")))
        }
        "resolve" => {
            let r = pos.get(2).cloned().unwrap_or_default();
            if flags.b("closed") == flags.b("retry") { crate::fail!("mandate resolve <ref> takes --closed (it was settled by hand) or --retry (decide it again)."); }
            let said = crate::coordinator::state::all(&socket).iter().find_map(|co| queue::of(co).iter().any(|i| i.s("ref") == r).then(|| queue::resolve(co, &r, flags.b("retry")))).unwrap_or_else(|| Err(crate::err::Error::from(format!("No decision {r}. See: herdr-cooker mandate list"))))?;
            Ok((json!({ "resolved": r }), said))
        }
        _ => crate::fail!("mandate takes: list, add --tasks <repo>/<from>-<to> --rights <right,…> [--machine | --project <repo>], revoke <id>, resolve <ref> --closed | --retry. Try: herdr-cooker help"),
    }
}
