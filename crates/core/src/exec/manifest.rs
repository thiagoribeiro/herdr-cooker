//! Publishing what a step made, in two phases. First the file: copied once from the file actually opened (hashed on the
//! way) to `artifacts/<hash>`, synced, renamed, its folder synced. Then the reference: an entry in the step's record. Only
//! an entry is an output: a file with none (a crash between, a failed record write) is kept and counts for nothing. A name
//! with an entry is never given other content. A folder beside the worktree is a place, not isolation: what a gate relies
//! on is the hash, checked again by `verify`.
use super::hash::{hex_of, of_reader, Tee};
use super::ids::{check, Ref};
use super::record::{self, Entry, Step};
use super::safe_open::open;
use super::status::Status;
use crate::err::{Error, Res};
use crate::store::durable::put_with;
use std::path::Path;

/// Publishes `rel` (under `root`) as the output `name` of an attempt that is `running` or waits for a human. The name must
/// be one of those its spec declares. The same name with the same content again is the entry already there; with other
/// content it is refused. A failure at any step leaves no entry, and the same call can be made again.
pub fn publish(r: &Ref, name: &str, root: &Path, rel: &str) -> Res<Entry> {
    check("output name", name)?;
    let now = record::must(r)?;
    if !now.spec.outputs.iter().any(|o| o == name) { crate::refuse!("{name} is not an output {}/{} declares", r.key.run, r.key.step); }
    let mut src = open(root, rel)?;
    let (_, (sha, size)) = put_with(&r.artifacts(), "artifact", true, |f| { let mut t = Tee::new(f); std::io::copy(&mut src, &mut t)?; Ok(t.done()) }, |(sha, _)| sha[super::hash::PREFIX.len()..].to_string())?;
    std::fs::File::open(r.dir())?.sync_all()?; // the folder of `artifacts` itself
    let entry = Entry { name: name.into(), sha, size };
    record::update(r, |s| {
        if !matches!(s.status, Status::Running | Status::NeedsHuman) { crate::refuse!("{}/{} is {:?}: it publishes while it runs", r.key.run, r.key.step, s.status); }
        match s.outputs.iter().find(|e| e.name == name) {
            Some(old) if *old == entry => {}
            Some(_) => crate::refuse!("{name} was published already, with other content: a published output is never replaced"),
            None => { s.outputs.push(entry.clone()); s.touch(); }
        }
        Ok(())
    })?;
    Ok(entry)
}
/// Whether an entry's file is there and is what its hash says (read again, once).
pub fn verify(r: &Ref, e: &Entry) -> Res<()> {
    let mut f = open(&r.artifacts(), hex_of(&e.sha)?).map_err(|err| Error::refused(format!("output {} cannot be read: {}", e.name, err.msg)))?;
    if f.metadata()?.len() != e.size || of_reader(&mut f)? != e.sha { crate::refuse!("output {} is not what its hash says (changed, or cut short)", e.name); }
    Ok(())
}
/// Every output the spec declares is published and still verifies.
pub fn verify_all(s: &Step) -> Res<()> {
    for name in &s.spec.outputs {
        let Some(e) = s.outputs.iter().find(|e| &e.name == name) else { crate::refuse!("output {name} is not published") };
        verify(&s.at(), e)?;
    }
    Ok(())
}
