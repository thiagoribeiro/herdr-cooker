//! One effect, once. The intent is written first and durably (a claim, with who holds it), the effect runs with no lock held, and
//! the receipt is written after. Whoever finds a claim with no receipt never runs the effect again on that account: if its holder is
//! alive it is `Busy`; if the holder is gone the effect's own `reconcile` asks the world (the engine, the disk) by id, and only a
//! "nothing was made" lets a new claim run it; anything else is `Unknown`, which a person settles. Shape of `exec::launch`, for
//! every effect of a workflow: a start's phases, each call to the engine, a check's spawn.
use crate::err::{Error, Res};
use crate::json::*;
use crate::store::files::{load_obj, with_lock, write_json_durable};
use crate::store::procid::{life, marker_of, Life};
use std::path::PathBuf;

/// What the effect says of itself.
pub enum Eff { Done(Value), NotDone(String), Unsure(String) }
/// What the world says of an effect whose claim has no receipt.
pub enum Recon { Happened(Value), NotHappened, Unknown(String) }
/// How a call ended.
#[derive(Debug)]
pub enum Out { Done(Value), Busy, NotDone(String), Unknown(String) }
impl Out {
    pub fn done(self) -> Res<Value> {
        match self {
            Out::Done(v) => Ok(v),
            Out::Busy => crate::refuse!("another process is doing this right now; look again in a moment"),
            Out::NotDone(m) => crate::refuse!("{m}"),
            Out::Unknown(m) => crate::refuse!("it is not known whether this happened ({m}); nothing is done again: `workflow settle` says what is true"),
        }
    }
}
fn path(run: &str, key: &str) -> Res<PathBuf> {
    crate::exec::ids::check("effect key", &key.replace([':', '@'], "-"))?;
    Ok(super::dir(run)?.join("effects").join(format!("{}.json", key.replace(':', "_"))))
}
fn read(run: &str, key: &str) -> Res<Option<Obj>> { load_obj(&path(run, key)?) }
fn write(run: &str, key: &str, o: &Obj) -> Res<()> { write_json_durable(&path(run, key)?, &Value::Object(o.clone())) }
fn fresh(detail: &Value) -> Obj { obj(json!({ "claim": crate::util::uuid(), "owner": marker_of(std::process::id() as i64), "state": "claimed", "detail": detail, "at": crate::clock::now() })) }
/// The receipt of an effect, if it has one.
pub fn receipt(run: &str, key: &str) -> Res<Option<Value>> { Ok(read(run, key)?.filter(|o| o.s("state") == "done").map(|o| o.at("result").clone())) }
/// Reuse a replay while it is uncertain, or when it already answered for this engine attempt.
pub fn replay_index(run: &str, prefix: &str, from: &str) -> Res<usize> {
    for n in 0.. {
        let Some(o) = read(run, &format!("{prefix}{n}"))? else { return Ok(n) };
        if o.s("state") != "done" || o.at("detail").s("from") == from { return Ok(n); }
    }
    unreachable!()
}
/// The claim as it is: its detail, and whether the effect is done.
pub fn state(run: &str, key: &str) -> Res<Option<(String, Value)>> { Ok(read(run, key)?.map(|o| (o.t("state"), o.at("detail").clone()))) }
/// Changes the record only while it is still this claim.
fn cas(run: &str, key: &str, claim: &str, f: impl FnOnce(&mut Obj)) -> Res<bool> {
    with_lock(&format!("workflow:{run}"), || {
        let Some(mut o) = read(run, key)? else { return Ok(false) };
        if o.s("claim") != claim || o.s("state") == "done" { return Ok(false); }
        f(&mut o); write(run, key, &o)?; Ok(true)
    })
}
fn held(o: &Obj) -> bool { o.s("state") == "claimed" && life(o.at("owner")) != Life::Gone }
enum Step { Mine(String), Done(Value), Busy, Check(Obj) }
fn take(run: &str, key: &str, detail: &Value) -> Res<Step> {
    with_lock(&format!("workflow:{run}"), || {
        let Some(o) = read(run, key)? else { let o = fresh(detail); write(run, key, &o)?; return Ok(Step::Mine(o.t("claim"))) };
        if o.s("state") == "done" { return Ok(Step::Done(o.at("result").clone())); }
        // a holder that may still be running keeps it; one that is gone, or that said it was unsure, is looked into
        if held(&o) { return Ok(Step::Busy); }
        Ok(Step::Check(o))
    })
}
/// Runs `effect` once for `key` (see the module). `detail` is kept with the claim for whoever reconciles it.
pub fn once(run: &str, key: &str, detail: &Value, effect: impl FnOnce() -> Eff, reconcile: impl FnOnce(&Value) -> Recon) -> Res<Out> {
    let claim = match take(run, key, detail)? {
        Step::Mine(c) => c,
        Step::Done(v) => return Ok(Out::Done(v)),
        Step::Busy => return Ok(Out::Busy),
        Step::Check(o) => match reconcile(o.at("detail")) {
            Recon::Happened(v) => { let old = o.t("claim"); if !cas(run, key, &old, |o| { o.put("state", "done"); o.put("result", v.clone()); })? { return Ok(Out::Busy); } return Ok(Out::Done(v)); }
            Recon::Unknown(m) => return Ok(Out::Unknown(m)),
            // nothing was made: a new claim, won by one caller only
            Recon::NotHappened => {
                let new = fresh(detail); let (old, mine) = (o.t("claim"), new.t("claim"));
                if !cas(run, key, &old, |o| *o = new.clone())? { return Ok(Out::Busy); }
                mine
            }
        },
    };
    Ok(match effect() {
        Eff::Done(v) => { if !cas(run, key, &claim, |o| { o.put("state", "done"); o.put("result", v.clone()); })? { return Err(Error::new(format!("the claim of {key} was taken over while its effect ran"))); } Out::Done(v) }
        Eff::NotDone(m) => { with_lock(&format!("workflow:{run}"), || { if read(run, key)?.is_some_and(|o| o.s("claim") == claim) { let _ = std::fs::remove_file(path(run, key)?); } Ok(()) })?; Out::NotDone(m) }
        Eff::Unsure(m) => { cas(run, key, &claim, |o| { o.put("state", "unsure"); o.put("why", m.clone()); })?; Out::Unknown(m) }
    })
}
/// A person says what is true of an effect that is not known: it happened (a receipt) or it did not (the claim is dropped).
pub fn settle(run: &str, key: &str, happened: bool, by: &str) -> Res<()> {
    with_lock(&format!("workflow:{run}"), || {
        let Some(mut o) = read(run, key)? else { crate::refuse!("{key} has no claim in {run}") };
        if o.s("state") == "done" { crate::refuse!("{key} is done already"); }
        if held(&o) { crate::refuse!("{key} is still held by a process: it cannot be settled"); }
        if happened { o.put("state", "done"); o.put("result", json!({ "settled_by": by })); write(run, key, &o) } else { std::fs::remove_file(path(run, key)?)?; Ok(()) }
    })
}
/// For a test that plays a crash: the holder of this claim is no longer a process.
pub fn disown(run: &str, key: &str) -> Res<()> {
    with_lock(&format!("workflow:{run}"), || { let Some(mut o) = read(run, key)? else { return Ok(()) }; o.put("owner", json!({ "pid": 0 })); write(run, key, &o) })
}
