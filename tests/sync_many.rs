//! Many tasks of one repo bringing main in at the same moment (one fetch at a time, shared, never "cannot lock ref"),
//! a remote whose main branch is not called main and was never named here, and a remote that cannot be reached
//! before the push or at the merge: the work waits as "behind main", is never failed for it, and goes on by itself.
//! The tests that run the board in a foreign locale (pt_BR) catch the fix only where that locale is installed; the one
//! with a stand-in `git` and the one on the source prove it anywhere.
use crate::common;
use common::*;
use serde_json::json;
use std::path::Path;
use sw::actions::{finish_line, talk};
use sw::json::*;
use sw::store::tasks::{update, Change};

fn housekeep(w: &World) { sw::housekeeping::housekeeping(&w.socket, sw::housekeeping::Force::Yes); }
fn holds(dir: &Path, sha: &str) -> bool { common::worktrees::git(dir, &["merge-base", "--is-ancestor", sha, "HEAD"]).is_ok() }
/// Someone else pushes to `branch` at the remote: what they pushed.
fn they_push(w: &World, branch: &str, file: &str) -> String {
    let other = w.base.join("other");
    if !other.exists() { git(&w.base, &["clone", "-q", &w.base.join("origin.git").display().to_string(), &other.display().to_string()]); }
    git(&other, &["fetch", "-q", "origin"]); git(&other, &["checkout", "-q", "-B", branch, &format!("origin/{branch}")]);
    std::fs::write(other.join(file), "theirs\n").unwrap(); git(&other, &["add", "-A"]); git(&other, &["commit", "-qm", "theirs"]); git(&other, &["push", "-q", "origin", branch]);
    git(&other, &["rev-parse", "HEAD"])
}

#[test]
fn six_tasks_of_one_repo_bringing_main_in_at_the_same_moment_all_get_it() {
    let w = world_with(Opts { repo: true, origin: true, settings: json!({ "review.when": "never" }), ..Default::default() });
    let ids: Vec<String> = (0..6).map(|i| {
        w.script(json!({ "worker": [{ "files": { format!("f{i}.txt"): "mine\n" }, "commit": format!("task {i}"), "note": "Done." }] }));
        let id = w.add(&format!("Task {i}"));
        delegate(&id);
        assert_eq!(settle(&id).s("stage"), "approval", "{}", task(&id).at("failure"));
        id
    }).collect();
    // main moves at the remote, and every task's worktree asks for it at once: each its own thread, as six runners would
    for round in 0..3 {
        let target = they_push(&w, "main", &format!("theirs{round}.txt"));
        let tasks: Vec<Obj> = ids.iter().map(|id| task(id)).collect();
        let found: Vec<sw::sync::Synced> = std::thread::scope(|s| {
            let runs: Vec<_> = tasks.iter().map(|t| s.spawn(move || sw::sync::sync_main(t, t.s("worktree")))).collect();
            runs.into_iter().map(|r| r.join().unwrap()).collect()
        });
        for (t, r) in tasks.iter().zip(&found) {
            assert_eq!(r.status, "merged", "round {round}, {}: {}", t.s("id"), r.detail);
            assert_eq!(r.target, target); assert!(holds(Path::new(t.s("worktree")), &target));
        }
    }
}

#[test]
fn a_remote_main_not_called_main_and_never_named_here_is_asked_of_the_remote_and_kept_up_with() {
    let w = world_with(Opts { repo: true, origin: true, settings: json!({ "review.when": "never" }), ..Default::default() });
    let _locale = foreign_locale(&w);
    // origin's main branch is trunk, and this clone was never told (a remote added by hand: no origin/HEAD)
    let bare = w.base.join("origin.git");
    git(&w.root, &["push", "-q", "origin", "main:trunk"]);
    git(&bare, &["symbolic-ref", "HEAD", "refs/heads/trunk"]);
    git(&w.root, &["push", "-q", "origin", "--delete", "main"]);
    git(&w.root, &["update-ref", "-d", "refs/remotes/origin/main"]);
    assert!(common::worktrees::git(&w.root, &["symbolic-ref", "-q", "refs/remotes/origin/HEAD"]).is_err());
    w.script(json!({ "worker": [{ "note": "Which one?" }, { "files": { "a.txt": "mine\n" }, "commit": "mine", "note": "Done." }] }));
    let id = w.add("Trunk");
    delegate(&id);
    let t = settle(&id);
    assert_eq!(t.s("stage"), "asks");
    // a new task's start asks origin which branch is its main
    assert_eq!(git(&w.root, &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"]), "origin/trunk"); assert_eq!(t.s("from"), "origin/HEAD");
    // one started before that (from your checkout's commit), with origin/HEAD unknown again: the sync asks origin too
    git(&w.root, &["remote", "set-head", "origin", "--delete"]);
    git(&w.root, &["update-ref", "-d", "refs/remotes/origin/trunk"]); // not even a copy of trunk here (renamed at the remote)
    update(&id, |t| { t.put("from", "HEAD"); Ok(Change::Write) }).unwrap();
    let target = they_push(&w, "trunk", "theirs.txt");
    talk::tell(&id, "The first one.", false).unwrap();
    let t = settle(&id);
    assert_eq!(t.s("stage"), "approval", "{}", t.at("failure")); assert!(t.at("syncBlocked").is_null(), "{}", t.at("syncBlocked"));
    assert_eq!(t.s("syncedTo"), target); assert!(holds(Path::new(t.s("worktree")), &target));
}

#[test]
fn a_finished_turn_whose_remote_cannot_be_reached_at_all_waits_before_its_push_and_goes_on_by_itself() {
    let w = world_with(Opts { repo: true, origin: true, settings: json!({ "review.when": "never" }), ..Default::default() });
    let (bare, gone) = (w.base.join("origin.git").display().to_string(), w.base.join("gone.git").display().to_string());
    w.script(json!({ "worker": [{ "note": "Which one?" }, { "files": { "a.txt": "mine\n" }, "commit": "mine", "note": "Done." }] }));
    let id = w.add("Offline");
    delegate(&id);
    assert_eq!(settle(&id).s("stage"), "asks");
    // neither fetching nor pushing works
    git(&w.root, &["remote", "set-url", "origin", &gone]);
    talk::tell(&id, "The first one.", false).unwrap();
    let t = settle(&id);
    assert_eq!(t.s("stage"), "approval", "{}", t.at("failure")); assert!(t.at("failure").is_null(), "{}", t.at("failure")); assert!(!t.b("reviewedHead")); assert!(!t.b("pr"));
    assert!(t.at("syncBlocked").s("why").starts_with("main could not be fetched (origin is not a repository the board can read"), "{}", t.at("syncBlocked"));
    assert!(t.at("syncBlocked").s("why").ends_with("and the branch could not be pushed"), "{}", t.at("syncBlocked"));
    assert!(t.at("syncBlocked").s("detail").contains("does not appear to be a git repository"));
    assert!(t.s("msg").starts_with("Behind main")); assert_ne!(row(&id).s("state"), "error");
    assert!(finish_line::approve(&id, None, false).unwrap_err().msg.contains("behind main and cannot be approved yet"));
    // still unreachable at the next try: it keeps waiting, and still goes on by itself later
    update(&id, |t| { t.put("syncRetryAt", sw::clock::now() - 1); Ok(Change::Write) }).unwrap();
    housekeep(&w);
    let t = settle(&id);
    assert_eq!(t.s("stage"), "approval"); assert!(t.at("syncBlocked").b("rerun"), "{}", t.at("syncBlocked")); assert!(t.at("failure").is_null());
    // the remote answers: pushed, its pull request opened, and ready to approve
    git(&w.root, &["remote", "set-url", "origin", &bare]);
    update(&id, |t| { t.put("syncRetryAt", sw::clock::now() - 1); Ok(Change::Write) }).unwrap();
    housekeep(&w);
    let t = settle(&id);
    assert_eq!(t.s("stage"), "approval", "{}", t.at("failure")); assert!(t.at("syncBlocked").is_null(), "{}", t.at("syncBlocked"));
    assert!(t.b("pr")); assert!(t.b("reviewedHead"));
    assert_eq!(git(&w.root, &["ls-remote", "--heads", "origin", t.s("branch")]).split('\t').next().unwrap(), git(Path::new(t.s("worktree")), &["rev-parse", "HEAD"]));
    finish_line::approve(&id, None, false).unwrap();
    assert_eq!(settle(&id).s("stage"), "done");
}

#[test]
fn a_merge_that_cannot_fetch_main_waits_as_behind_main_and_is_not_failed_and_goes_on_once_the_remote_answers() {
    let w = world_with(Opts { repo: true, origin: true, settings: json!({ "review.when": "never" }), ..Default::default() });
    let _locale = foreign_locale(&w);
    let id = to_approval(&w, "Approved");
    // main cannot be fetched now, pushing still works
    let (bare, gone) = (w.base.join("origin.git").display().to_string(), w.base.join("gone.git").display().to_string());
    git(&w.root, &["remote", "set-url", "--push", "origin", &bare]);
    git(&w.root, &["remote", "set-url", "origin", &gone]);
    finish_line::approve(&id, None, false).unwrap();
    let t = settle(&id);
    assert_eq!(t.s("stage"), "approval"); assert!(t.at("failure").is_null(), "{}", t.at("failure")); assert!(!t.b("mergeFailed")); assert!(t.at("mergeIntent").is_null());
    assert!(t.at("syncBlocked").s("why").starts_with("main could not be fetched (origin is not a repository the board can read"), "{}", t.at("syncBlocked"));
    assert!(t.at("syncBlocked").s("detail").contains("What git said (git fetch origin main):"), "{}", t.at("syncBlocked"));
    assert!(t.s("msg").starts_with("Behind main")); assert_ne!(row(&id).s("state"), "error");
    assert!(!gh_log(&w).contains("pr merge"), "nothing merged on a main it could not see");
    // the remote answers again: the board's own retry clears it, and the approval goes through
    git(&w.root, &["remote", "set-url", "origin", &bare]);
    update(&id, |t| { t.put("syncRetryAt", sw::clock::now() - 1); Ok(Change::Write) }).unwrap();
    housekeep(&w);
    let t = settle(&id);
    assert_eq!(t.s("stage"), "approval"); assert!(t.at("syncBlocked").is_null(), "{}", t.at("syncBlocked"));
    finish_line::approve(&id, None, false).unwrap();
    let t = settle(&id);
    assert_eq!(t.s("stage"), "done", "{}", t.at("failure"));
}

#[test]
fn a_lock_file_left_in_the_way_is_named_in_plain_words_and_the_work_waits_behind_main_until_it_is_gone() {
    let w = world_with(Opts { repo: true, origin: true, settings: json!({ "review.when": "never" }), ..Default::default() });
    let _locale = foreign_locale(&w);
    let id = to_approval(&w, "Locked");
    let lock = w.root.join(".git/refs/remotes/origin/main.lock");
    std::fs::write(&lock, "").unwrap();
    they_push(&w, "main", "theirs.txt");
    let t = task(&id);
    let r = sw::sync::sync_main(&t, t.s("worktree"));
    assert_eq!(r.status, "error");
    assert!(r.detail.starts_with(&format!("git's lock file {} stayed in the way on every try", lock.display())), "{}", r.detail);
    assert!(sw::sync::held_why(&r).starts_with("main could not be fetched (git's lock file"), "{}", sw::sync::held_why(&r));
    std::fs::remove_file(&lock).unwrap();
    assert_eq!(sw::sync::sync_main(&t, t.s("worktree")).status, "merged");
}

#[test]
fn git_2_53s_reference_already_exists_is_a_held_lock_only_when_its_lock_file_is_there() {
    use std::os::unix::fs::PermissionsExt;
    let w = world_with(Opts { repo: true, origin: true, settings: json!({ "review.when": "never" }), ..Default::default() });
    let id = to_approval(&w, "Exists");
    they_push(&w, "main", "theirs.txt");
    // what git 2.53 prints for this (quoted in PR #250; gits 2.43 to 2.56 here still name the lock file), said by origin's upload-pack
    let said = "error: fetching ref refs/remotes/origin/main failed: reference already exists";
    let up = w.base.join("upload-pack");
    std::fs::write(&up, format!("#!/bin/sh\necho x >> \"$0.calls\"\necho '{said}' >&2\nexit 1\n")).unwrap();
    std::fs::set_permissions(&up, std::fs::Permissions::from_mode(0o755)).unwrap();
    git(&w.root, &["config", "remote.origin.uploadpack", &up.display().to_string()]);
    let calls = || std::fs::read_to_string(w.base.join("upload-pack.calls")).unwrap_or_default().lines().count();
    let t = task(&id);
    // no lock file: a real conflict, said once in git's own words
    let r = sw::sync::sync_main(&t, t.s("worktree"));
    assert_eq!(r.status, "error");
    assert!(r.detail.starts_with("fetching ref refs/remotes/origin/main failed: reference already exists."), "{}", r.detail);
    assert_eq!(calls(), 1);
    // the lock file in the repo's common git dir, the task asking from its own worktree: tried again, and named
    let lock = w.root.join(".git/refs/remotes/origin/main.lock");
    std::fs::write(&lock, "").unwrap();
    let r = sw::sync::sync_main(&t, t.s("worktree"));
    let named = std::fs::canonicalize(&lock).unwrap();
    assert!(r.detail.starts_with(&format!("git's lock file {} stayed in the way on every try", named.display())), "{}", r.detail);
    assert_eq!(calls(), 4, "tried three times");
    std::fs::remove_file(&lock).unwrap();
    git(&w.root, &["config", "--unset", "remote.origin.uploadpack"]);
    assert_eq!(sw::sync::sync_main(&t, t.s("worktree")).status, "merged");
}

/// Proves the fix without a locale installed: a `git` that answers in Portuguese unless both LC_ALL and LANGUAGE are C
/// stands in for the real one, so the words the classifiers read are English only if the child was asked in C.
#[test]
fn git_cmd_sets_c_on_the_child_and_what_it_says_is_classified() {
    use sw::store::fetch::{no_such_branch, unreachable};
    use std::os::unix::fs::PermissionsExt;
    let w = world_with(Opts { repo: true, ..Default::default() });
    let before = std::env::var("LC_ALL").ok();
    let bin = w.base.join("fake-bin");
    std::fs::create_dir_all(&bin).unwrap();
    // The stand-in is on the PATH of the whole test program, where other tests run side by side: it answers only in this
    // test's own folder and is the real git anywhere else.
    let script = format!("#!/bin/sh\ncase \"$(pwd -P)\" in '{root}') ;; *) PATH=${{PATH#'{bin}':}}; exec git \"$@\" ;; esac\nif [ \"$LC_ALL\" = C ] && [ \"$LANGUAGE\" = C ]; then c=\"fatal: couldn't find remote ref nope\"; n=\"fatal: unable to access 'https://x/': Could not resolve host: x\"; else c='fatal: nao foi possivel encontrar a referencia remota nope'; n='fatal: nao foi possivel resolver o host: x'; fi\nif [ \"$1\" = fetch ]; then echo \"$c\" >&2; else echo \"$n\" >&2; fi\nexit 128\n", root = w.root.display(), bin = bin.display());
    std::fs::write(bin.join("git"), script).unwrap();
    std::fs::set_permissions(bin.join("git"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
    let (branch, net) = {
        let _locale = foreign_locale(&w);
        let _path = scoped_env(&w, &[("PATH", &path)]);
        let said = |args: &[&str]| { let (status, out, err) = sw::store::repos::git_full(&w.root, args, 10000); assert_eq!(status, 128); format!("{out}{err}") };
        let (a, b) = (said(&["fetch", "origin", "nope"]), said(&["ls-remote", "origin"]));
        assert_eq!(std::env::var("LC_ALL").unwrap(), "pt_BR.UTF-8", "the board's own environment is left alone");
        (a, b)
    };
    assert!(no_such_branch(&branch) && !unreachable(&branch), "{branch}");
    assert!(unreachable(&net) && !no_such_branch(&net), "{net}");
    assert_eq!(std::env::var("LC_ALL").ok(), before, "the guard gives the earlier locale back");
}

/// Every git child of the board is made by `git_cmd` (the 8 places that start one: git_out, git_full, fetch's quiet_git,
/// flow's git_quiet, delegate's quiet_git, the ignored-files check, the branch-name check, the docs map): the program's
/// own source names `Command::new("git")` once.
#[test]
fn only_git_cmd_starts_git() {
    fn walk(d: &Path, hits: &mut Vec<String>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() { walk(&p, hits); } else if p.extension().is_some_and(|x| x == "rs") && std::fs::read_to_string(&p).unwrap().contains("Command::new(\"git\")") { hits.push(p.display().to_string()); }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut hits = vec![];
    for d in ["crates", "src"] { walk(&root.join(d), &mut hits); }
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert!(hits[0].ends_with("crates/core/src/store/repos.rs"), "{hits:?}");
}
