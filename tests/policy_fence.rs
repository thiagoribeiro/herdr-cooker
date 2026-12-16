//! The fence is the OS's, not the prompt's: a role that does not write has the unit's folders (also both git folders) read-only except its
//! attempt's own, a role that writes has only its protected paths read-only, and a step that needs the mount where none can be made does not
//! start. Tools a role denies are the program's own flags, or the step is not started. A manual task is left as it was.
use crate::common;
use common::step::*;
use common::*;
use serde_json::json;
use std::path::Path;
use std::process::Command;
use sw::exec::launch::claim_launch;
use sw::exec::record::{Spec, Unit};
use sw::exec::status::Status;
use sw::json::*;
use sw::plan::sandbox::Tool;

fn spec_of(u: &Unit, role: &str, writes: bool) -> Spec { Spec { role: role.into(), unit: u.clone(), writes, params: json!({}), inputs: vec![], outputs: vec!["out.md".into()] } }
fn policy(protected: &[&str]) -> String {
    authorized(json!({ "schema_version": 1, "protected": protected, "roles": {
        "reader": { "writes": false, "outputs": ["out.md"], "tools": { "shell": false, "web": false, "mcp": false } },
        "writer": { "writes": true, "outputs": ["out.md"] }, "plain": { "writes": true, "outputs": ["out.md"] } } }))
}
/// The row of a claimed step, as `start` makes it.
fn row(w: &World, s: &sw::exec::record::Step) -> sw::store::tasks::Task { let c = claim_launch(&s.at()).unwrap(); sw::step::start::make_row(&w.root, s, &c, "go").unwrap() }
/// Runs `script` in the mount of this fence, in `tree`: did it succeed?
fn in_mount(f: &sw::plan::sandbox::Fence, tree: &Path, script: &str) -> bool {
    let words = Tool::Bwrap.wrap(&f);
    Command::new(&words[0]).args(&words[1..]).args(["sh", "-c", script]).current_dir(tree).env("T", tree).output().unwrap().status.success()
}

#[test]
fn real_programs_a_reader_cannot_write_the_unit_nor_either_git_folder_and_a_writer_cannot_write_its_protected_paths() {
    let w = world();
    if let Some(why) = Tool::Bwrap.why_not(&w.base) { eprintln!("skipped: {why}"); return; }
    let _e = scoped_env(&w, &[("HERDR_COOKER_SANDBOX", "bwrap")]);
    let (ur, uw) = (unit(&w, "ur"), unit(&w, "uw"));
    for u in [&ur, &uw] { put(u, "src/a.txt", "a\n"); put(u, "tests/t.txt", "t\n"); commit(u, "base"); }
    let h = policy(&["tests"]);
    // A role that does not write.
    let sr = planned_under(&h, "r", spec_of(&ur, "reader", false));
    let fr = sw::plan::sandbox::fence(&row(&w, &sr)).unwrap();
    let tree_r = Path::new(&ur.worktree).canonicalize().unwrap();
    std::fs::create_dir_all(tree_r.join(sw::step::result::dir(&sr.at()))).unwrap();
    let dir = sw::step::result::dir(&sr.at());
    let ok = |script: &str| in_mount(&fr, &tree_r, script);
    assert!(ok(&format!("echo done > {dir}/result.json")), "its own attempt folder is the one place it writes");
    for (what, script) in [("a file", "echo x > src/a.txt"), ("a new file", "echo x > new.txt"), ("through `..`", "echo x > src/../src/a.txt"), ("a delete", "rm src/a.txt"), ("a rename", "mv src src2"),
        ("through a link", "ln -s \"$T/src\" /tmp/__l 2>/dev/null; echo x > \"$T/src/./a.txt\""), ("git commit", "git commit -q --allow-empty -m x"), ("a branch (common git folder)", "git branch intruder"),
        ("git checkout of a file", "git checkout -q -- src/a.txt && echo x > src/a.txt")] {
        assert!(!ok(script), "{what} must be refused");
    }
    assert!(ok("cat src/a.txt > /dev/null && git log -1 > /dev/null"), "reading and running still work");
    assert_eq!(git(&tree_r, &["branch", "--list", "intruder"]), "");
    // A role that writes: the protected paths only.
    let sw_ = planned_under(&h, "w", spec_of(&uw, "writer", true));
    let fw = sw::plan::sandbox::fence(&row(&w, &sw_)).unwrap();
    let tree = Path::new(&uw.worktree).canonicalize().unwrap();
    let ok = |script: &str| in_mount(&fw, &tree, script);
    assert!(ok("echo x > src/a.txt && echo y > new.txt && git add -A"), "it writes the unit");
    for (what, script) in [("a protected file", "echo x > tests/t.txt"), ("a new one in it", "echo x > tests/n.txt"), ("a delete", "rm tests/t.txt"), ("a rename of it", "mv tests tests2"), ("through a link", "ln -s tests/t.txt l; echo x > l")] {
        assert!(!ok(script), "{what} must be refused");
    }
    assert_eq!(std::fs::read_to_string(tree.join("tests/t.txt")).unwrap(), "t\n");
    // A writer with nothing protected, and the reader: neither makes, edits or removes an authorization, by any path.
    let hash = sw::exec::policy::dir().join(format!("{}.json", h.strip_prefix("sha256:").unwrap()));
    let forged = format!("{}.json", "0".repeat(64));
    let p = planned_in("r3", &policy(&[]), "p", spec_of(&unit(&w, "up"), "plain", true));
    let fp = sw::plan::sandbox::fence(&row(&w, &p)).unwrap();
    let up = Path::new(&unit(&w, "up").worktree).canonicalize().unwrap();
    let (dir, hash) = (sw::exec::policy::dir(), hash.display().to_string());
    // Nor the runs' records: a baseline or an approval is what a gate reads, so an agent that wrote one would approve its own commit.
    let at = |s: &sw::exec::record::Step, n: &str| s.at().dir().join(n).display().to_string();
    for (who, f, t, s) in [("a reader", &fr, &tree_r, &sr), ("a writer with protected paths", &fw, &tree, &sw_), ("a writer with nothing protected", &fp, &up, &p)] {
        for (what, script) in [("a baseline", format!("echo '{{}}' > {}", at(s, "baseline.json"))), ("an approval", format!("echo '{{}}' > {}", at(s, "approval.json"))), ("the record of the step", format!("echo '{{}}' > {}", at(s, "step.json"))), ("a record of a run", format!("mkdir {}/r9", sw::exec::ids::root().display())),("a new record", format!("echo '{{}}' > {}/{forged}", dir.display())), ("an edit of the record", format!("echo '{{}}' > {hash}")), ("its removal", format!("rm {hash}")), ("the key", format!("echo x > {}/.key", dir.display()))] {
            assert!(!in_mount(f, t, &script), "{who}: {what} must be refused");
        }
    }
    assert!(sw::exec::policy::get(&h).is_ok() && !dir.join(&forged).exists(), "nothing of it reached the folder");
}
#[test]
fn a_protected_path_behind_a_link_fences_the_whole_tree_and_a_step_that_needs_a_mount_where_none_can_be_made_does_not_start() {
    let w = world();
    let _e = scoped_env(&w, &[("HERDR_COOKER_SANDBOX", "bwrap")]);
    let (ul, un) = (unit(&w, "ul"), unit(&w, "un"));
    put(&ul, "real/t.txt", "t\n"); std::os::unix::fs::symlink("real", Path::new(&ul.worktree).join("tests")).unwrap(); commit(&ul, "base");
    let s = planned_under(&policy(&["tests"]), "l", spec_of(&ul, "writer", true));
    let f = sw::plan::sandbox::fence(&row(&w, &s)).unwrap();
    assert!(f.guard.iter().any(|g| g == &Path::new(&ul.worktree).canonicalize().unwrap()), "a link along the path: the whole worktree is guarded");
    // No mount: nothing is claimed, said in words.
    drop(_e);
    let _none = scoped_env(&w, &[("HERDR_COOKER_SANDBOX", "none")]);
    put(&un, "tests/t.txt", "t\n"); commit(&un, "base");
    let h = policy(&["tests"]);
    let s = planned_under(&h, "n", spec_of(&un, "writer", true));
    let e = sw::step::start::start(&w.root, &s.at(), "go").unwrap_err().msg;
    assert!(e.contains("needs the OS mount") && e.contains("nothing was started"), "{e}");
    assert_eq!((now(&s.at()).status, rows_of(&s.at())), (Status::Planned, 0));
    let r = planned_under(&h, "n2", spec_of(&un, "reader", false));
    assert!(sw::step::start::start(&w.root, &r.at(), "go").is_err(), "a reader needs the mount, always");
    // A writer with nothing protected needs it too: the human's authorizations are read-only for every step's agent.
    let p = planned_in("r2", &policy(&[]), "p", spec_of(&un, "plain", true));
    assert!(sw::step::start::start(&w.root, &p.at(), "go").unwrap_err().msg.contains("nothing was started"));
    assert_eq!((now(&p.at()).status, rows_of(&p.at())), (Status::Planned, 0));
}
#[test]
fn a_step_starts_in_its_mount_with_its_tools_denied_by_the_programs_own_flags_and_a_manual_task_is_left_alone() {
    let w = world();
    let _e = scoped_env(&w, &[("HERDR_COOKER_SANDBOX", "bwrap")]);
    let u = unit(&w, "u1");
    put(&u, "src/a.txt", "a\n"); commit(&u, "base");
    let s = planned_under(&policy(&[]), "r", spec_of(&u, "reader", false));
    claude_is("2.1.348");
    w.script(json!({ "worker": [{ "status": "working" }] }));
    let id = start(&w, &s.at());
    let t = settle_row(&id);
    assert_eq!((t.s("stage"), now(&s.at()).status), ("working", Status::Running), "{}", t.s("msg"));
    let pane = w.pane_of(&t);
    assert!(pane.at("agent").b("boxed"), "started in the mount: {pane}");
    let argv: Vec<String> = t.arr("argv").iter().map(text).collect();
    let at = argv.iter().position(|a| a == "--tools").unwrap_or_else(|| panic!("{argv:?}"));
    assert_eq!(argv[at + 1], "Read,Grep,Glob,Edit,Write,NotebookEdit", "shell, web and mcp denied: the allow list of the rest");
    assert!(argv.iter().any(|a| a == "--strict-mcp-config"));
    // The programs' own table: a class a program has no flag for is not run there.
    assert_eq!(sw::agents::tools::deny_args("claude", &["edit", "shell"]).unwrap(), ["--tools", "Read,Grep,Glob,WebFetch,WebSearch"], "an allow list: the classes kept, nothing else");
    assert_eq!(sw::agents::tools::deny_args("claude", &["mcp"]).unwrap(), ["--strict-mcp-config"]);
    assert_eq!(sw::agents::tools::deny_args("claude", &["web", "mcp"]).unwrap(), ["--strict-mcp-config", "--tools", "Read,Grep,Glob,Edit,Write,NotebookEdit,Bash"]);
    assert!(sw::agents::tools::deny_args("codex", &["shell"]).unwrap_err().contains("no way to deny `shell`"));
    assert!(sw::agents::tools::deny_args("nonesuch", &["edit"]).is_err());
    assert_eq!(sw::agents::tools::deny_args("claude", &[]).unwrap(), Vec::<String>::new());
    // A task nobody put in a workflow: no flags, no argv kept; only the board's records are out of its reach now that a policy is authorized.
    let m = task(&w.add("By hand"));
    let f = sw::plan::sandbox::fence(&m).unwrap();
    assert!(f.guard.len() == 2 && f.hide[0].ends_with("policy/.key"), "the authorizations and the runs' records read-only, the key unread: nothing of its worktree: {:?}", f.guard);
    assert!(sw::policy::launch::tools(&m, "claude").unwrap().is_empty() && !m.b("boxed"));
}
#[test]
fn a_task_nobody_put_in_a_workflow_is_left_alone_until_a_policy_is_authorized_and_then_runs_where_the_key_is_unread() {
    let w = world();
    let _e = scoped_env(&w, &[("HERDR_COOKER_SANDBOX", "bwrap")]);
    let before = w.add("Before");
    assert!(sw::plan::sandbox::fence(&task(&before)).is_none() && !sw::plan::sandbox::boxed(&task(&before)), "no policy: as it always was");
    delegate(&before); settle(&before);
    assert_eq!(starts(&w).len(), 1, "{:?}", calls(&w));
    assert!(!calls(&w).iter().any(|c| c.contains("bwrap")), "{:?}", calls(&w));
    policy(&[]);
    let by_hand = w.add("By hand");
    delegate(&by_hand); settle(&by_hand);
    let boxed: Vec<String> = calls(&w).into_iter().filter(|c| c.starts_with("pane run") && c.contains("bwrap")).collect();
    assert_eq!(boxed.len(), 1, "{boxed:?}");
    let key = sw::exec::policy::dir().join(".key").canonicalize().unwrap().display().to_string();
    assert!(boxed[0].contains(&format!("--ro-bind /dev/null {key}")) && boxed[0].contains(&format!("--ro-bind {0} {0}", sw::exec::policy::dir().canonicalize().unwrap().display())), "{}", boxed[0]);
    // Nowhere to make the mount: it does not start, and says why (rather than start where the key could be read).
    drop(_e);
    let _none = scoped_env(&w, &[("HERDR_COOKER_SANDBOX", "none")]);
    let later = w.add("Later");
    let _ = sw::actions::start::delegate(&later, vec![]);
    let t = settle(&later);
    assert!(t.s("msg").contains("needs the OS mount"), "{} / {}", t.s("stage"), t.s("msg"));
    assert_eq!(starts(&w).len(), 2, "only the two before; nothing started in the open");
}
#[test]
fn real_programs_a_manual_agent_cannot_read_the_key_nor_write_a_record_of_the_board() {
    let w = world();
    if let Some(why) = Tool::Bwrap.why_not(&w.base) { eprintln!("skipped: {why}"); return; }
    let _e = scoped_env(&w, &[("HERDR_COOKER_SANDBOX", "bwrap")]);
    let h = policy(&[]);
    let (dir, root) = (sw::exec::policy::dir(), sw::exec::ids::root());
    std::fs::create_dir_all(root.join("r1")).unwrap(); // a run exists
    let f = sw::plan::sandbox::fence(&task(&w.add("By hand"))).unwrap();
    let words = Tool::Bwrap.wrap(&f);
    let run = |script: &str| Command::new(&words[0]).args(&words[1..]).args(["sh", "-c", script]).output().unwrap();
    let key = std::fs::read_to_string(dir.join(".key")).unwrap();
    assert!(!key.trim().is_empty());
    let seen = run(&format!("cat {}/.key", dir.display()));
    assert!(seen.stdout.is_empty() && !seen.status.success(), "the key cannot be read in the mount: {:?}", String::from_utf8_lossy(&seen.stdout));
    assert!(!String::from_utf8_lossy(&run(&format!("cat {}/*.json", dir.display())).stdout).contains(&key));
    for (what, script) in [("a record", format!("echo '{{}}' > {}/{}.json", dir.display(), "0".repeat(64))), ("its removal", format!("rm {}/{}.json", dir.display(), h.strip_prefix("sha256:").unwrap())), ("the key", format!("echo x > {}/.key", dir.display())), ("a run's record", format!("echo x > {}/r1/step.json", root.display()))] {
        assert!(!run(&script).status.success(), "{what} must be refused");
    }
    assert_eq!(std::fs::read_to_string(dir.join(".key")).unwrap(), key);
    // The rest of the machine is as it was: a manual task still writes where it did.
    assert!(run(&format!("echo x > {}/free.txt", w.base.display())).status.success());
}
#[test]
fn a_role_that_denies_a_class_is_not_started_on_a_program_whose_version_is_old_missing_or_not_a_version() {
    let w = world();
    let _e = scoped_env(&w, &[("HERDR_COOKER_SANDBOX", "bwrap")]);
    let u = unit(&w, "u1");
    put(&u, "src/a.txt", "a\n"); commit(&u, "base");
    let s = planned_under(&policy(&[]), "r", spec_of(&u, "reader", false));
    for v in ["2.1.300", "", "garbage", "2.1.x"] {
        claude_is(v);
        let e = sw::step::start::start(&w.root, &s.at(), "go").unwrap_err().msg;
        assert!(e.contains("tool arguments"), "{v:?}: {e}");
        assert_eq!((now(&s.at()).status, rows_of(&s.at())), (Status::Planned, 0), "{v:?}: before the claim, nothing made");
    }
    claude_is("2.1.348");
    w.script(json!({ "worker": [{ "status": "working" }] }));
    assert_eq!(settle_row(&start(&w, &s.at())).s("stage"), "working");
}
#[test]
fn the_ordinary_reviewer_of_a_task_and_the_boards_helper_calls_run_in_the_mount_once_a_policy_is_authorized_and_not_before() {
    let w = world_with(Opts { repo: true, settings: json!({ "review.rounds": 0 }), ..Default::default() });
    let _e = scoped_env(&w, &[("HERDR_COOKER_SANDBOX", "bwrap")]);
    let pass = json!({ "verdict": { "meets": true, "findings": [], "text": "Fine." } });
    let script = |f: &str| json!({ "worker": [{ "files": { f: "v1\n" }, "commit": "v1", "note": "Did v1." }], "reviewer": [pass.clone()] });
    let reviewer_start = |w: &World| -> Vec<String> { calls(w).into_iter().filter(|c| c.contains("-r ") && (c.starts_with("agent start") || c.starts_with("pane run"))).collect() };
    // No policy: the reviewer starts as it always did, and a helper runs as it did.
    assert!(sw::plan::sandbox::confined(Path::new("claude"), &[]).unwrap().is_none());
    w.script(script("a.txt"));
    let id = w.add("Before");
    delegate(&id); assert_eq!(settle(&id).s("stage"), "approval");
    assert!(reviewer_start(&w).iter().all(|c| c.starts_with("agent start") && !c.contains("bwrap")), "{:?}", reviewer_start(&w));
    // A policy is authorized: the worker AND its reviewer start in the mount, the key unread; so does a helper call.
    policy(&[]);
    w.script(script("b.txt"));
    let id = w.add("After");
    delegate(&id); assert_eq!(settle(&id).s("stage"), "approval");
    let after: Vec<String> = reviewer_start(&w).into_iter().filter(|c| c.starts_with("pane run")).collect();
    assert_eq!(after.len(), 1, "{:?}", reviewer_start(&w));
    assert!(after[0].contains("bwrap") && after[0].contains("--ro-bind /dev/null"), "{}", after[0]);
    let (first, words) = sw::plan::sandbox::confined(Path::new("claude"), &["-p".into(), "x".into()]).unwrap().unwrap();
    assert_eq!((first.to_string_lossy().as_ref(), &words[words.len() - 3..]), ("bwrap", &["claude".to_string(), "-p".into(), "x".into()][..]));
    drop(_e);
    let _none = scoped_env(&w, &[("HERDR_COOKER_SANDBOX", "none")]);
    assert!(sw::plan::sandbox::confined(Path::new("claude"), &[]).unwrap_err().contains("needs the OS mount"), "no mount, no helper call");
}
#[test]
fn real_programs_an_agent_cannot_take_the_data_folder_away_to_put_its_own_where_it_was() {
    let w = world();
    if let Some(why) = Tool::Bwrap.why_not(&w.base) { eprintln!("skipped: {why}"); return; }
    let _e = scoped_env(&w, &[("HERDR_COOKER_SANDBOX", "bwrap")]);
    policy(&[]);
    let data = sw::store::files::data_dir().canonicalize().unwrap();
    let f = sw::plan::sandbox::fence(&task(&w.add("By hand"))).unwrap();
    let words = Tool::Bwrap.wrap(&f);
    let run = |script: &str| Command::new(&words[0]).args(&words[1..]).args(["sh", "-c", script]).output().unwrap().status.success();
    let d = data.display().to_string();
    // The folder that holds the records, and each folder above it, cannot be renamed or moved; so no other can be made in its place.
    assert!(!run(&format!("mv {d} {d}.moved")), "the data folder");
    let base = w.base.canonicalize().unwrap();
    // The scope of every move below: this test's own folder, made new for it under the tests' temporary folder; its HOME, data folder and
    // worktrees are inside it, none is the person's.
    let tmp = std::path::PathBuf::from(std::env::var("TMPDIR").unwrap_or_else(|_| "/tmp".into())).canonicalize().unwrap();
    assert!(base.starts_with(&tmp) && base != tmp && data.starts_with(&base), "{} {}", base.display(), data.display());
    assert!(Path::new(&std::env::var("HOME").unwrap()).canonicalize().unwrap().starts_with(&base), "HOME is the test's own");
    for up in data.ancestors().skip(1).take_while(|a| a.starts_with(&base) || *a == base) { assert!(!run(&format!("mv {0} {0}.moved", up.display())), "{}", up.display()); }
    assert!(!run(&format!("mv {d}/policy {d}/policy.moved")) && !run(&format!("mv {d}/exec {d}/exec.moved")));
    assert!(data.exists() && data.join("policy").exists() && !Path::new(&format!("{d}.moved")).exists());
    // What the board lets it do is as it was: the rest of the data folder is written, and a new file made there.
    assert!(run(&format!("mkdir -p {d}/tasks/x && echo ok > {d}/tasks/x/f && rm -r {d}/tasks/x")));
}
#[test]
fn a_key_that_cannot_be_read_says_so_and_is_never_taken_for_a_forged_record() {
    let w = world();
    let h = policy(&[]);
    let key = sw::exec::policy::dir().join(".key");
    std::fs::set_permissions(&key, std::os::unix::fs::PermissionsExt::from_mode(0o000)).unwrap();
    let e = sw::exec::policy::get(&h).unwrap_err().msg;
    std::fs::set_permissions(&key, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
    assert!(e.contains("not readable here"), "{e}");
    assert!(sw::exec::policy::get(&h).is_ok());
    drop(w);
}
#[test]
fn real_programs_an_agent_in_the_mount_cannot_clear_the_budget_ledger_nor_ask_the_users_session_to_run_something_outside_it() {
    let w = world();
    if let Some(why) = Tool::Bwrap.why_not(&w.base) { eprintln!("skipped: {why}"); return; }
    let _e = scoped_env(&w, &[("HERDR_COOKER_SANDBOX", "bwrap")]);
    policy(&[]);
    let ledger = sw::store::files::data_dir().join("budget-ledger.json");
    std::fs::write(&ledger, "{\"owners\":{}}").unwrap();
    let f = sw::plan::sandbox::fence(&task(&w.add("By hand"))).unwrap();
    let words = Tool::Bwrap.wrap(&f);
    let run = |script: &str| Command::new(&words[0]).args(&words[1..]).args(["sh", "-c", script]).output().unwrap().status.success();
    for (what, script) in [("an edit of the ledger", format!("echo '{{\"edited\":1}}' > {}", ledger.display())), ("its removal", format!("rm {}", ledger.display()))] { assert!(!run(&script), "{what} must be refused"); }
    assert_eq!(std::fs::read_to_string(&ledger).unwrap(), "{\"owners\":{}}");
    // The user's own session: where it answers outside, it does not inside (a transient service is a command run outside the mount).
    let control = Command::new("systemd-run").args(["--user", "--pipe", "--quiet", "true"]).output();
    if control.map(|c| c.status.success()).unwrap_or(false) { assert!(!run("systemd-run --user --pipe --quiet true"), "systemd-run --user reached the user's manager from the mount"); }
    else { eprintln!("systemd-run --user does not answer here: that part skipped"); }
}
