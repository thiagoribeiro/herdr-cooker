//! Publishing artifacts: the file first (once, hashed as it is copied, synced, at its content address), the entry second;
//! an orphan file is not an output, a name is never given other content, and the source is the file that was opened, so
//! a link swapped in between has no effect.
use crate::common;
use common::exec::*;
use common::*;
use std::path::{Path, PathBuf};
use sw::exec::finish::{barrier, finish, End};
use sw::exec::manifest::{publish, verify};
use sw::exec::record;
use sw::exec::safe_open::after_each;
use sw::exec::status::{Outcome, Status};
use sw::store::durable::{inject, inject_nth, Phase};

fn tree(w: &World) -> PathBuf { let t = w.base.join("tree"); std::fs::create_dir_all(t.join("d")).unwrap(); t }
fn put(t: &Path, rel: &str, text: &str) { std::fs::write(t.join(rel), text).unwrap(); }
fn approve() -> End { End { status: Status::Completed, outcome: Some(Outcome::Approved), proof: None, usage: None } }
fn files(r: &sw::exec::ids::Ref) -> Vec<String> { let mut v: Vec<String> = std::fs::read_dir(r.artifacts()).map(|d| d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default(); v.sort(); v }

#[test]
fn a_published_output_is_at_its_hash_verifies_and_the_same_publish_again_is_the_same_entry() {
    let w = world();
    let (t, r) = (tree(&w), running("a", "u", true, &["plan.md"]));
    put(&t, "d/plan.md", "the plan");
    let e = publish(&r, "plan.md", &t, "d/plan.md").unwrap();
    assert_eq!((e.sha.clone(), e.size), (sha_of(b"the plan"), 8));
    assert_eq!(files(&r), vec![e.sha.trim_start_matches("sha256:").to_string()]);
    assert_eq!(publish(&r, "plan.md", &t, "d/plan.md").unwrap(), e);
    assert_eq!(record::must(&r).unwrap().outputs, vec![e.clone()]);
    verify(&r, &e).unwrap();
    assert_eq!(barrier(&finish(&r, approve()).unwrap()), Ok(()));
}
fn sha_of(b: &[u8]) -> String { sw::exec::hash::of_reader(&mut &b[..]).unwrap() }
#[test]
fn a_published_name_is_never_given_other_content_and_only_declared_outputs_are_published() {
    let w = world();
    let (t, r) = (tree(&w), running("a", "u", true, &["plan.md"]));
    put(&t, "plan.md", "one");
    let e = publish(&r, "plan.md", &t, "plan.md").unwrap();
    put(&t, "plan.md", "two"); // the agent edited it afterwards
    assert!(publish(&r, "plan.md", &t, "plan.md").unwrap_err().msg.contains("never replaced"));
    assert_eq!(record::must(&r).unwrap().outputs, vec![e.clone()]);
    verify(&r, &e).unwrap();
    assert!(publish(&r, "extra.md", &t, "plan.md").unwrap_err().msg.contains("declares"));
    finish(&r, approve()).unwrap();
    assert!(publish(&r, "plan.md", &t, "plan.md").is_err(), "an ended attempt publishes nothing");
}
#[test]
fn paths_that_leave_the_tree_or_are_not_plain_files_are_refused() {
    let w = world();
    let (t, r) = (tree(&w), running("a", "u", true, &["o"]));
    let outside = w.base.join("outside"); std::fs::create_dir_all(&outside).unwrap(); std::fs::write(outside.join("secret"), "s3cret").unwrap();
    put(&t, "ok", "x");
    std::os::unix::fs::symlink(outside.join("secret"), t.join("link")).unwrap();
    std::os::unix::fs::symlink(&outside, t.join("dirlink")).unwrap();
    for bad in ["", "..", "../outside/secret", "/etc/passwd", "d/../ok", "./ok", "d//x", "d/", "link", "dirlink/secret", "d"] {
        assert!(publish(&r, "o", &t, bad).is_err(), "{bad:?}");
    }
    assert!(files(&r).is_empty() && record::must(&r).unwrap().outputs.is_empty());
}
#[test]
fn a_link_swapped_in_between_the_check_and_the_copy_cannot_lead_out_of_the_tree() {
    let w = world();
    let (t, r) = (tree(&w), running("a", "u", true, &["o"]));
    let outside = w.base.join("outside"); std::fs::create_dir_all(&outside).unwrap(); std::fs::write(outside.join("x.txt"), "secret").unwrap();
    put(&t, "d/x.txt", "mine");
    // The folder is replaced by a link once it has been opened: what is read is still the file under the folder opened.
    let (t2, o2) = (t.clone(), outside.clone());
    after_each(Some(Box::new(move |i| if i == 0 { std::fs::rename(t2.join("d"), t2.join("d.moved")).unwrap(); std::os::unix::fs::symlink(&o2, t2.join("d")).unwrap(); })));
    let e = publish(&r, "o", &t, "d/x.txt").unwrap();
    assert_eq!(e.sha, sha_of(b"mine"));
    // The file is replaced by a link once it has been opened: the open file is what is copied.
    after_each(None);
    std::fs::remove_file(t.join("d")).unwrap(); std::fs::rename(t.join("d.moved"), t.join("d")).unwrap();
    let r2 = running("b", "u2", true, &["o"]);
    let (t3, o3) = (t.clone(), outside.clone());
    after_each(Some(Box::new(move |i| if i == 1 { std::fs::remove_file(t3.join("d/x.txt")).unwrap(); std::os::unix::fs::symlink(o3.join("x.txt"), t3.join("d/x.txt")).unwrap(); })));
    assert_eq!(publish(&r2, "o", &t, "d/x.txt").unwrap().sha, sha_of(b"mine"));
    after_each(None);
    // And with the link already there before it starts, it is refused.
    assert!(publish(&running("c", "u3", true, &["o"]), "o", &t, "d/x.txt").is_err());
}
#[test]
fn a_write_that_fails_leaves_no_partial_artifact_and_no_entry_and_the_publish_can_be_repeated() {
    let w = world();
    let (t, r) = (tree(&w), running("a", "u", true, &["o"]));
    put(&t, "f", "content");
    for ph in [Phase::Create, Phase::Write, Phase::SyncFile, Phase::Rename] {
        inject(Some(ph));
        assert!(publish(&r, "o", &t, "f").is_err(), "{ph:?}");
        inject(None);
        assert!(files(&r).is_empty() && record::must(&r).unwrap().outputs.is_empty(), "{ph:?}: {:?}", files(&r));
    }
    // After the rename the file is there but is not an output; a gate does not take it.
    inject(Some(Phase::SyncDir));
    assert!(publish(&r, "o", &t, "f").unwrap_err().msg.contains("not confirmed"));
    inject(None);
    assert_eq!(files(&r).len(), 1);
    assert!(record::must(&r).unwrap().outputs.is_empty());
    assert!(finish(&r, approve()).unwrap_err().msg.contains("not published"));
    publish(&r, "o", &t, "f").unwrap();
    assert_eq!(files(&r).len(), 1, "the same content is the same file");
}
#[test]
fn an_entry_that_cannot_be_recorded_is_no_output_and_one_recorded_but_not_confirmed_is_found_on_repeat() {
    let w = world();
    let (t, r) = (tree(&w), running("a", "u", true, &["o"]));
    put(&t, "f", "content");
    for ph in [Phase::Create, Phase::Write, Phase::SyncFile, Phase::Rename] {
        inject_nth(ph, 1); // the file's own write passes, the entry's does not
        assert!(publish(&r, "o", &t, "f").is_err(), "{ph:?}");
        inject(None);
        assert!(record::must(&r).unwrap().outputs.is_empty(), "{ph:?}");
        assert!(finish(&r, approve()).is_err(), "{ph:?}: an orphan is not an output");
    }
    inject_nth(Phase::SyncDir, 1);
    assert!(publish(&r, "o", &t, "f").unwrap_err().msg.contains("not confirmed"));
    inject(None);
    assert_eq!(record::must(&r).unwrap().outputs.len(), 1, "the entry is in place");
    publish(&r, "o", &t, "f").unwrap();
    assert_eq!(record::must(&r).unwrap().outputs.len(), 1);
    assert!(finish(&r, approve()).is_ok());
}
#[test]
fn a_tampered_cut_short_or_replaced_output_fails_verify_and_closes_the_gate() {
    let w = world();
    let t = tree(&w);
    put(&t, "f", "content");
    for (i, damage) in ["tamper", "cut", "link"].iter().enumerate() {
        let r = running(&format!("s{i}"), &format!("u{i}"), true, &["o"]);
        let e = publish(&r, "o", &t, "f").unwrap();
        let file = r.artifacts().join(e.sha.trim_start_matches("sha256:"));
        match *damage {
            "tamper" => std::fs::write(&file, "CONTENT").unwrap(),
            "cut" => std::fs::write(&file, "conte").unwrap(),
            _ => { std::fs::remove_file(&file).unwrap(); std::os::unix::fs::symlink(t.join("f"), &file).unwrap(); }
        }
        assert!(verify(&r, &e).is_err(), "{damage}");
        assert!(finish(&r, approve()).is_err(), "{damage}");
    }
}
