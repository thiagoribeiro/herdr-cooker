//! Who a process is: a marker's process is alive, gone or unknown; only an alive one is ever signalled (never a reused
//! pid, a foreign process, an old or startless marker, one that cannot be looked at, a zombie, or a group not its own).
use crate::common;
use common::*;
use serde_json::{json, Value};
use std::process::{Child, Command, Stdio};
use sw::json::*;
use sw::store::procid::{inspect, judge, life, marker_alive, marker_of, signal_marker, Info, Life, Seen};

fn sleeper() -> Child { Command::new("sleep").arg("60").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap() }
/// One that started in another tick (they are 10 ms apart on Linux: two spawned together can share one).
fn another(a: &Child) -> Child { for _ in 0..500 { let mut b = sleeper(); if start_of(&b) != start_of(a) { return b; } done(&mut b); } panic!("no process ever started in another tick than {}", start_of(a)) }
fn runs(c: &mut Child) -> bool { c.try_wait().unwrap().is_none() }
fn done(c: &mut Child) { let _ = c.kill(); let _ = c.wait(); }
fn start_of(c: &Child) -> String { sw::store::files::proc_start(c.id() as i64).unwrap() }
fn mark(c: &Child, start: Value) -> Value { json!({ "pid": c.id(), "start": start }) }
fn until(mut f: impl FnMut() -> bool) -> bool { let end = std::time::Instant::now() + std::time::Duration::from_secs(20); while std::time::Instant::now() < end { if f() { return true; } std::thread::sleep(std::time::Duration::from_millis(10)); } false }
/// The same process's start as an older version wrote it: the tick alone.
fn bare(start: &str) -> String { start.rsplit(':').next().unwrap().to_string() }
fn never_signalled(m: &Value, c: &mut Child) {
    assert!(!signal_marker(m, libc::SIGTERM, false) && !signal_marker(m, libc::SIGKILL, true), "{m}");
    assert!(runs(c), "{m} ended it");
}
fn zombie() -> Child {
    let c = Command::new("sh").args(["-c", "exit 0"]).spawn().unwrap();
    assert!(until(|| matches!(inspect(c.id() as i64), Seen::Info(i) if i.zombie)), "it did not end");
    c
}

#[test]
fn a_start_names_a_process_and_its_own_marker_is_alive_and_may_be_signalled() {
    let mut a = sleeper(); let mut b = another(&a);
    let (sa, sb) = (start_of(&a), start_of(&b));
    assert_eq!(sa, start_of(&a));
    assert_ne!(sa, sb);
    assert!(sa.starts_with(if cfg!(target_os = "macos") { "m1:" } else { "l1:" }), "{sa}");
    let m = Value::Object(marker_of(a.id() as i64));
    assert_eq!((life(&m), marker_alive(&m)), (Life::Alive, true));
    assert!(signal_marker(&m, libc::SIGTERM, false));
    assert!(until(|| a.try_wait().unwrap().is_some()) && runs(&mut b));
    assert_eq!(life(&m), Life::Gone);
    done(&mut b);
}

#[test]
fn a_reused_pid_or_foreign_process_is_gone_and_never_signalled() {
    let mut a = sleeper(); let mut b = another(&a);
    let m = mark(&a, json!(start_of(&b))); // a's number, with the start of another process
    assert_eq!((life(&m), marker_alive(&m)), (Life::Gone, false));
    never_signalled(&m, &mut a);
    // Another user's process (init): the start is not its own either.
    let init = json!({ "pid": 1, "start": start_of(&a) });
    assert_eq!(life(&init), if matches!(inspect(1), Seen::Info(_)) { Life::Gone } else { Life::Unknown });
    assert!(!signal_marker(&init, libc::SIGTERM, true));
    done(&mut a); done(&mut b);
}

#[test]
fn an_old_numeric_start_no_start_or_another_platform_s_start_is_unknown_kept_and_never_signalled() {
    let mut a = sleeper();
    let other = if cfg!(target_os = "macos") { "l1:b:1".to_string() } else { "m1:1.000000".to_string() };
    for start in [json!(bare(&start_of(&a))), json!(""), Value::Null, json!(other), json!("l9:x:1")] {
        let m = mark(&a, start);
        assert_eq!((life(&m), marker_alive(&m)), (Life::Unknown, true), "{m}");
        never_signalled(&m, &mut a);
    }
    let startless = json!({ "pid": a.id() });
    assert_eq!(life(&startless), Life::Unknown);
    never_signalled(&startless, &mut a);
    done(&mut a);
}

#[cfg(not(target_os = "macos"))]
#[test]
fn an_old_numeric_start_that_differs_is_another_process_gone_and_not_kept_busy() {
    let mut a = sleeper();
    let tick: u64 = bare(&start_of(&a)).parse().unwrap();
    let m = mark(&a, json!((tick - 500).to_string())); // a dead runner's pid, taken by this one since
    assert_eq!((life(&m), marker_alive(&m)), (Life::Gone, false));
    never_signalled(&m, &mut a);
    done(&mut a);
}

#[cfg(not(target_os = "macos"))]
#[test]
fn a_start_from_another_boot_is_gone_and_never_signalled() {
    let mut a = sleeper();
    let s = start_of(&a);
    let tick = bare(&s);
    let m = mark(&a, json!(format!("l1:00000000-0000-0000-0000-000000000000:{tick}"))); // the same tick, after a reboot
    assert_eq!(life(&m), Life::Gone);
    never_signalled(&m, &mut a);
    done(&mut a);
}

#[test]
fn what_cannot_be_looked_at_is_unknown_and_what_is_not_there_is_gone() {
    let start = json!("l1:b:1");
    let info = |s: &str, zombie: bool| Seen::Info(Info { start: s.into(), zombie, pgid: 5 });
    let m = json!({ "pid": 5, "start": "l1:b:1" });
    assert_eq!(judge(&m, &Seen::Denied), Life::Unknown);
    assert_eq!(judge(&m, &Seen::None), Life::Gone);
    assert_eq!(judge(&m, &info("l1:b:1", false)), Life::Alive);
    assert_eq!(judge(&m, &info("l1:b:2", false)), Life::Gone);
    assert_eq!(judge(&m, &info("l1:b:1", true)), Life::Gone, "a zombie runs nothing");
    assert_eq!(judge(&json!({ "pid": 5, "start": "1" }), &info("l1:b:1", true)), Life::Gone);
    assert_eq!(judge(&json!({ "pid": 0, "start": start }), &info("l1:b:1", false)), Life::Gone);
    // A process that is really there but not ours to look at stays out of reach: init is never signalled.
    assert!(!signal_marker(&json!({ "pid": 1, "start": "l1:b:1" }), libc::SIGTERM, true));
}

#[test]
fn a_zombie_is_not_running_is_gone_and_ends_at_once() {
    let mut z = zombie();
    let pid = z.id() as i64;
    assert!(!sw::herdr::procs::running(pid));
    assert_eq!(life(&Value::Object(marker_of(pid))), Life::Gone);
    assert!(sw::leftovers::procs::end(&[pid as i32]).is_empty());
    z.wait().unwrap();
}

#[test]
fn a_signal_follows_the_start_it_was_first_looked_at_with() {
    let mut a = sleeper();
    let pid = a.id() as i64;
    let sig = |start: Value| sw::herdr::procs::signal(&json!({ "pid": pid, "start": start }), libc::SIGTERM);
    assert!(!sig(Value::Null) && !sig(json!("l1:b:1")));
    assert!(runs(&mut a));
    assert!(sig(json!(sw::store::files::proc_start(pid))));
    assert!(until(|| a.try_wait().unwrap().is_some()));
}

/// A shell that starts a sleeper and says its pid; the shell leads a group of its own when `lead`.
fn shell(lead: bool) -> (Child, i32) {
    let mut c = Command::new("sh");
    c.args(["-c", "sleep 60 & echo $!; wait"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    if lead { sw::runner::detach(&mut c); }
    let mut c = c.spawn().unwrap();
    let mut line = String::new();
    std::io::BufRead::read_line(&mut std::io::BufReader::new(c.stdout.as_mut().unwrap()), &mut line).unwrap();
    let kid = line.trim().parse().unwrap();
    (c, kid)
}

#[test]
fn a_group_is_signalled_only_when_the_marked_process_leads_it() {
    let (mut lead, kid) = shell(true);
    assert!(signal_marker(&Value::Object(marker_of(lead.id() as i64)), libc::SIGTERM, true));
    assert!(until(|| lead.try_wait().unwrap().is_some() && !sw::herdr::procs::running(kid as i64)), "the group did not end");
    // One that does not lead its group (it shares this test program's own): only itself is signalled.
    let (mut shared, kid) = shell(false);
    assert!(signal_marker(&Value::Object(marker_of(shared.id() as i64)), libc::SIGTERM, true));
    assert!(until(|| shared.try_wait().unwrap().is_some()));
    assert!(sw::herdr::procs::running(kid as i64), "its group was signalled");
    unsafe { libc::kill(kid, libc::SIGKILL); }
}

fn runner_of(id: &str, m: Value) { sw::store::tasks::update(id, |t| { t.put("runner", m.clone()); t.put("stage", "working"); Ok(sw::store::tasks::Change::Write) }).unwrap(); }
fn working() -> (World, String) {
    let w = world_with(Opts { repo: true, ..Default::default() });
    w.script(json!({ "worker": [{ "status": "working" }] }));
    let id = w.add("Long work");
    delegate(&id);
    assert_eq!(settle(&id).s("stage"), "working");
    (w, id)
}

#[test]
fn stop_ends_the_runner_it_marks_and_never_a_foreign_or_unverified_one() {
    let (_w, id) = working();
    let mut foreign = sleeper(); let mut other = another(&foreign);
    for m in [mark(&foreign, json!(start_of(&other))), mark(&foreign, json!(bare(&start_of(&foreign)))), json!({ "pid": foreign.id() })] {
        runner_of(&id, m.clone());
        sw::actions::talk::stop(&id).unwrap();
        assert!(runs(&mut foreign), "stop ended a process that is not the runner: {m}");
    }
    let mut runner = Command::new("sleep");
    runner.arg("60").stdin(Stdio::null());
    sw::runner::detach(&mut runner);
    let mut runner = runner.spawn().unwrap();
    runner_of(&id, Value::Object(marker_of(runner.id() as i64)));
    sw::actions::talk::stop(&id).unwrap();
    assert!(until(|| runner.try_wait().unwrap().is_some()), "stop left the marked runner");
    done(&mut foreign); done(&mut other);
}

#[test]
fn clear_never_signals_a_runner_that_is_not_the_marked_one() {
    let (_w, id) = working();
    let mut foreign = sleeper(); let mut other = another(&foreign);
    runner_of(&id, mark(&foreign, json!(start_of(&other))));
    let _ = sw::actions::archive::clear(&id);
    assert!(runs(&mut foreign), "clear ended a process that is not the runner");
    done(&mut foreign); done(&mut other);
}

#[cfg(target_os = "macos")]
#[test]
fn macos_names_a_process_by_its_start_to_the_microsecond_and_sees_a_zombie() {
    let mut a = sleeper();
    let s = start_of(&a);
    let (sec, micro) = s.strip_prefix("m1:").unwrap().split_once('.').unwrap();
    assert!(sec.parse::<u64>().unwrap() > 0 && micro.len() == 6, "{s}");
    let z = zombie();
    assert!(!sw::herdr::procs::running(z.id() as i64));
    done(&mut a);
}
