//! Writing state whole or not at all, and reading it as missing, valid or corrupt: a failed write keeps the old file, a
//! write that failed after its rename says so, concurrent writers never share a temporary file, and a corrupt task,
//! counter, receipt or ledger is an error that keeps its bytes (and repeats nothing).
use crate::common;
use common::*;
use serde_json::{json, Value};
use sw::json::*;
use std::path::{Path, PathBuf};
use sw::store::durable::{inject, keep_evidence, unsupported, Phase};
use sw::store::files::{bump, dir_of, load_json, load_obj, read_json, write_atomic, write_json_durable};

fn names(dir: &Path) -> Vec<String> { let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect(); v.sort(); v }
fn evidence(file: &Path) -> Vec<PathBuf> {
    let name = format!("{}.corrupt-", file.file_name().unwrap().to_string_lossy());
    std::fs::read_dir(file.parent().unwrap()).unwrap().map(|e| e.unwrap().path()).filter(|p| p.file_name().unwrap().to_string_lossy().starts_with(&name)).collect()
}
fn batch(words: &[&str]) -> sw::err::Res<(Value, String)> {
    sw::cli::batch::command(&sw::cli::flags::parse(&words.iter().map(|s| s.to_string()).collect::<Vec<_>>()))
}

#[test]
fn a_write_that_fails_before_its_rename_keeps_the_old_file_and_leaves_no_temporary() {
    let w = world();
    let f = w.root.join("state.json");
    write_json_durable(&f, &json!({ "v": 1 })).unwrap();
    for phase in [Phase::Create, Phase::Write, Phase::SyncFile, Phase::Rename] {
        inject(Some(phase));
        assert!(write_json_durable(&f, &json!({ "v": 2 })).is_err(), "{phase:?}");
        inject(None);
        assert_eq!(read_json(&f).unwrap(), json!({ "v": 1 }), "{phase:?}");
        assert_eq!(names(&w.root).iter().filter(|n| n.ends_with(".tmp")).count(), 0, "{phase:?}");
    }
    write_json_durable(&f, &json!({ "v": 3 })).unwrap();
    assert_eq!(read_json(&f).unwrap(), json!({ "v": 3 }));
}

#[test]
fn a_write_whose_folder_sync_fails_is_in_place_and_says_it_is_not_confirmed() {
    let w = world();
    let f = w.root.join("state.json");
    write_json_durable(&f, &json!({ "v": 1 })).unwrap();
    inject(Some(Phase::SyncDir));
    let e = write_json_durable(&f, &json!({ "v": 2 })).unwrap_err();
    inject(None);
    assert!(e.msg.contains("not confirmed on disk"), "{}", e.msg);
    assert_eq!(read_json(&f).unwrap(), json!({ "v": 2 }), "the rename was the commit: nothing is rolled back");
    assert_eq!(names(&w.root).iter().filter(|n| n.ends_with(".tmp")).count(), 0);
    // A plain write has no folder sync to fail.
    inject(Some(Phase::SyncDir));
    write_atomic(&f, b"{\"v\":3}").unwrap();
    inject(None);
}

#[test]
fn only_an_unsupported_full_sync_may_fall_back_to_a_plain_one() {
    for e in [libc::ENOTSUP, libc::ENOTTY, libc::EINVAL] { assert!(unsupported(Some(e))); }
    for e in [libc::EIO, libc::ENOSPC, libc::EBADF, libc::EACCES] { assert!(!unsupported(Some(e))); }
    assert!(!unsupported(None));
}

#[test]
fn writers_of_one_file_in_one_process_never_share_a_temporary_and_the_file_is_always_whole() {
    let w = world();
    let f = w.root.join("shared.json");
    std::thread::scope(|s| {
        for t in 0..8 {
            let f = &f;
            s.spawn(move || for n in 0..25 { write_json_durable(f, &json!({ "t": t, "n": n, "pad": "x".repeat(2000) })).unwrap(); });
        }
        for _ in 0..50 { if let Some(v) = read_json(&f) { assert_eq!(v["pad"].as_str().unwrap().len(), 2000); } }
    });
    assert_eq!(names(&w.root).iter().filter(|n| n.contains("shared")).count(), 1, "{:?}", names(&w.root));
}

#[test]
fn a_file_is_missing_valid_or_corrupt_and_what_could_not_be_read_is_kept_once_as_a_copy() {
    let w = world();
    let f = w.root.join("a.json");
    assert!(load_json(&f).unwrap().is_none() && load_obj(&f).unwrap().is_none());
    std::fs::write(&f, r#"{"a":1}"#).unwrap();
    assert_eq!(load_obj(&f).unwrap().unwrap()["a"], 1);
    std::fs::write(&f, "").unwrap();
    assert!(load_json(&f).is_err());
    assert!(evidence(&f).is_empty(), "an empty file holds nothing to keep");
    std::fs::write(&f, r#"{"a":1,"b":"cut"#).unwrap();
    let e = load_json(&f).unwrap_err();
    assert!(e.msg.contains("corrupt") && e.msg.contains("a.json"), "{}", e.msg);
    assert!(read_json(&f).is_none(), "the lenient read still says None");
    let kept = evidence(&f);
    assert_eq!(kept.len(), 1);
    assert_eq!(std::fs::read(&kept[0]).unwrap(), br#"{"a":1,"b":"cut"#);
    assert_eq!(std::fs::metadata(&kept[0]).unwrap().permissions().readonly(), true);
    let _ = load_json(&f); let _ = read_json(&f);
    assert_eq!(evidence(&f).len(), 1, "the same bytes are kept once");
    // A copy, not the file: what happens to the original later does not touch it.
    std::fs::write(&f, "[1,2,3]").unwrap();
    assert!(load_obj(&f).is_err() && load_json(&f).unwrap().is_some(), "an array is valid JSON but no object");
    assert_eq!(std::fs::read(&kept[0]).unwrap(), br#"{"a":1,"b":"cut"#);
    keep_evidence(&f, b"x"); keep_evidence(&f, b"x");
    assert_eq!(evidence(&f).len(), 3);
}

#[test]
fn a_corrupt_task_file_is_an_error_that_is_not_overwritten_and_not_no_such_task() {
    let w = world();
    let id = w.add("Keep me");
    let file = dir_of(&id).join("task.json");
    let whole = std::fs::read(&file).unwrap();
    let cut = &whole[..whole.len() / 2];
    std::fs::write(&file, cut).unwrap();
    let e = sw::store::tasks::find(&id).unwrap_err();
    assert!(e.msg.contains("corrupt") && !e.msg.contains("No task"), "{}", e.msg);
    let e = sw::store::tasks::patch(&id, |t| t.put("stage", "progress")).unwrap_err();
    assert!(e.msg.contains("corrupt"), "{}", e.msg);
    assert_eq!(std::fs::read(&file).unwrap(), cut, "nothing was written over it");
    assert!(sw::store::tasks::get(&id).is_none());
    assert_eq!(std::fs::read(&evidence(&file)[0]).unwrap(), cut);
    // Put back, it is a task again.
    std::fs::write(&file, &whole).unwrap();
    assert_eq!(sw::store::tasks::find(&id).unwrap().s("id"), id);
}

#[test]
fn a_corrupt_counter_is_an_error_and_a_task_number_is_never_given_twice() {
    let w = world();
    let first = w.add("One");
    let seq = dir_of(&first).parent().unwrap().join("seq");
    assert_eq!(std::fs::read_to_string(&seq).unwrap().trim(), "1");
    std::fs::write(&seq, "").unwrap();
    assert!(sw::store::tasks::create(&w.root, "Two", "", None).is_err());
    std::fs::write(&seq, "\"x\"").unwrap();
    assert!(sw::store::tasks::create(&w.root, "Two", "", None).is_err());
    assert_eq!(sw::store::tasks::find(&first).unwrap().s("title"), "One");
    std::fs::remove_file(&seq).unwrap();
    assert_eq!(bump(&seq).unwrap(), 1);
    assert_eq!(bump(&seq).unwrap(), 2);
}

#[test]
fn a_corrupt_receipt_refuses_and_repeats_no_effect_and_a_write_that_failed_after_its_marker_is_fenced() {
    let w = world();
    let (a, b) = (w.add("First"), w.add("Second"));
    // A receipt cut short: nothing is archived, and its bytes are kept.
    let name = sw::coordinator::rules_news::hash("r1");
    let file = sw::store::files::data_dir().join("operations").join(format!("{name}.json"));
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, r#"{"requestId":"r1","signature":{"act"#).unwrap();
    let e = batch(&["batch", "archive", &a, "--request-id", "r1"]).unwrap_err();
    assert!(e.msg.contains("corrupt"), "{}", e.msg);
    assert!(!task(&a).b("archivedAt"));
    assert_eq!(evidence(&file).len(), 1);
    // The write of the marker is committed but not confirmed: the effect is not run, and a retry refuses to guess.
    inject(Some(Phase::SyncDir));
    let e = batch(&["batch", "archive", &b, "--request-id", "r2"]).unwrap_err();
    inject(None);
    assert!(e.msg.contains("not confirmed"), "{}", e.msg);
    assert!(!task(&b).b("archivedAt"));
    let e = batch(&["batch", "archive", &b, "--request-id", "r2"]).unwrap_err();
    assert!(e.msg.contains("uncertain outcome"), "{}", e.msg);
    assert!(!task(&b).b("archivedAt"), "the effect was never repeated");
}

#[test]
fn a_corrupt_budget_ledger_stops_work_and_is_not_replaced() {
    let _w = world();
    let file = sw::store::files::data_dir().join("budget-ledger.json");
    std::fs::write(&file, r#"{"version":1,"window":"#).unwrap();
    let e = sw::budget::status().unwrap_err();
    assert!(e.msg.contains("unreadable") && e.msg.contains("corrupt"), "{}", e.msg);
    assert_eq!(std::fs::read(&file).unwrap(), br#"{"version":1,"window":"#);
    assert_eq!(evidence(&file).len(), 1);
}
