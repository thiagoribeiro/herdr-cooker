//! The fingerprint a gate relies on is of bytes, not of `git status`: two edits of one dirty file are two fingerprints, a link put where a
//! file was is another, an untracked file counts, a file git ignores does not (unless it is protected: then every file and folder under
//! it counts, bytes and permissions, whatever git or the run's own folder say), and the run's own artifacts folder is the only thing left out.
use crate::common;
use common::step::*;
use common::*;
use std::path::Path;
use sw::exec::seal::{changed, take};

fn status(u: &sw::exec::record::Unit) -> String { git(Path::new(&u.worktree), &["status", "--porcelain"]) }

#[test]
fn two_edits_of_one_dirty_file_with_the_same_status_are_two_fingerprints() {
    let w = world();
    let u = unit(&w, "u1");
    put(&u, "src/a.txt", "one\n"); commit(&u, "a");
    let tree = Path::new(&u.worktree);
    put(&u, "src/a.txt", "two\n");
    let (first, st) = (take(tree, &[], "r1").unwrap(), status(&u));
    put(&u, "src/a.txt", "three\n");
    let second = take(tree, &[], "r1").unwrap();
    assert_eq!(status(&u), st, "git sees nothing new: it is still ` M`");
    assert_eq!(changed(&first, &second).as_deref(), Some("files of the unit changed"));
    assert_eq!(changed(&second, &take(tree, &[], "r1").unwrap()), None, "the same bytes are the same fingerprint");
}
#[test]
fn a_link_put_where_a_file_was_a_new_file_a_move_of_head_and_an_edit_of_a_protected_file_each_change_it_and_say_so() {
    let w = world();
    let u = unit(&w, "u1");
    put(&u, "tests/t.txt", "same\n"); put(&u, "same.txt", "same\n"); put(&u, "ignored/.keep", ""); put(&u, ".gitignore", "build/\n"); commit(&u, "base");
    let tree = Path::new(&u.worktree);
    let prot = vec!["tests".to_string()];
    let base = take(tree, &prot, "r1").unwrap();
    assert_eq!(base.protected.keys().collect::<Vec<_>>(), ["tests", "tests/t.txt"]);
    // A link to a file with the same bytes is no longer that file; and it is never followed.
    std::fs::remove_file(tree.join("tests/t.txt")).unwrap();
    std::os::unix::fs::symlink(tree.join("same.txt"), tree.join("tests/t.txt")).unwrap();
    assert_eq!(changed(&base, &take(tree, &prot, "r1").unwrap()).as_deref(), Some("protected file `tests/t.txt` changed"));
    std::fs::remove_file(tree.join("tests/t.txt")).unwrap(); put(&u, "tests/t.txt", "same\n");
    assert_eq!(changed(&base, &take(tree, &prot, "r1").unwrap()), None, "put back, it is as it was");
    // A new untracked file counts; one git ignores, and the run's own artifacts, do not.
    put(&u, "build/out.bin", "x"); put(&u, ".herdr-cooker/step/r1/s/0-1/result.json", "{}");
    assert_eq!(changed(&base, &take(tree, &prot, "r1").unwrap()), None);
    put(&u, "new.txt", "n");
    assert_eq!(changed(&base, &take(tree, &prot, "r1").unwrap()).as_deref(), Some("files of the unit changed"));
    std::fs::remove_file(tree.join("new.txt")).unwrap();
    // The same bytes under another commit are another HEAD: a manual commit is seen.
    git(tree, &["commit", "-q", "--allow-empty", "-m", "manual"]);
    assert!(changed(&base, &take(tree, &prot, "r1").unwrap()).unwrap().starts_with("HEAD moved"));
}
#[test]
fn a_protected_path_that_is_not_there_or_not_inside_the_tree_is_refused() {
    let w = world();
    let u = unit(&w, "u1");
    let tree = Path::new(&u.worktree);
    for bad in ["nope/t.txt", "../x", "/etc/passwd", ""] { assert!(take(tree, &[bad.to_string()], "r1").is_err(), "{bad}"); }
}
#[test]
fn a_protected_path_counts_by_bytes_and_permissions_even_where_git_ignores_it_or_the_runs_folder_is_left_out() {
    let w = world();
    let u = unit(&w, "u1");
    put(&u, ".gitignore", "secret/\nlocked.txt\n.herdr-cooker/\n"); put(&u, "src/a.txt", "a\n"); commit(&u, "base");
    put(&u, "secret/accept/t1.txt", "ok\n"); put(&u, "locked.txt", "ok\n"); put(&u, ".herdr-cooker/step/r1/p/t.txt", "ok\n");
    let tree = Path::new(&u.worktree);
    let prot: Vec<String> = ["secret", "locked.txt", ".herdr-cooker/step/r1/p"].map(String::from).to_vec();
    let base = take(tree, &prot, "r1").unwrap();
    // The folder and what is under it (each file and each folder), though git sees none of them and `own` is the run's folder.
    assert_eq!(base.protected.keys().map(String::as_str).collect::<Vec<_>>(), [".herdr-cooker/step/r1/p", ".herdr-cooker/step/r1/p/t.txt", "locked.txt", "secret", "secret/accept", "secret/accept/t1.txt"]);
    assert_eq!(status(&u).contains("secret"), false, "git cannot see it");
    let again = || changed(&base, &take(tree, &prot, "r1").unwrap());
    assert_eq!(again(), None);
    // Each way to change it, after the baseline, is seen: a byte, a new file, a deleted one, a permission, a link put in its place, one in the run's own folder.
    for (what, change, undo) in [
        ("a byte of an ignored file", Box::new(|| put(&u, "locked.txt", "OK\n")) as Box<dyn Fn()>, Box::new(|| put(&u, "locked.txt", "ok\n")) as Box<dyn Fn()>),
        ("a new file in an ignored folder", Box::new(|| put(&u, "secret/accept/t2.txt", "x")), Box::new(|| std::fs::remove_file(tree.join("secret/accept/t2.txt")).unwrap())),
        ("a deleted file", Box::new(|| std::fs::remove_file(tree.join("secret/accept/t1.txt")).unwrap()), Box::new(|| put(&u, "secret/accept/t1.txt", "ok\n"))),
        ("a permission", Box::new(|| std::fs::set_permissions(tree.join("locked.txt"), std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap()), Box::new(|| std::fs::set_permissions(tree.join("locked.txt"), std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap())),
        ("a file of the run's own folder, when protected", Box::new(|| put(&u, ".herdr-cooker/step/r1/p/t.txt", "weaker")), Box::new(|| put(&u, ".herdr-cooker/step/r1/p/t.txt", "ok\n"))),
        ("a link put where a file was", Box::new(|| { std::fs::remove_file(tree.join("secret/accept/t1.txt")).unwrap(); std::os::unix::fs::symlink(tree.join("locked.txt"), tree.join("secret/accept/t1.txt")).unwrap(); }), Box::new(|| { std::fs::remove_file(tree.join("secret/accept/t1.txt")).unwrap(); put(&u, "secret/accept/t1.txt", "ok\n"); })),
    ] {
        change();
        assert!(again().unwrap_or_default().contains("protected file"), "{what}: {:?}", again());
        undo();
        assert_eq!(again(), None, "{what}, put back");
    }
}
