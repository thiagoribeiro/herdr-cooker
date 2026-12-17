//! The pinned engine: only the program of the pinned hash is ever run, and (with `HERDR_COOKER_REAL=1` and `HERDR_COOKER_DAGU`
//! naming the release's program) the real Dagu takes a run by its id once and refuses the same id again.
use crate::common;
use common::*;
use sw::json::*;
use sw::workflow::dagu::{self, Dagu};
use sw::workflow::engine::Engine;

#[test]
fn a_program_that_is_not_the_pinned_one_is_never_run_and_a_missing_one_says_where_it_goes() {
    let w = world();
    let other = w.base.join("dagu");
    std::fs::write(&other, "#!/bin/sh\necho 2.29.4\n").unwrap();
    let e = dagu::check(&other).err().unwrap().msg;
    assert!(e.contains("is not the pinned Dagu 2.29.4"), "{e}");
    let e = dagu::check(&w.base.join("nowhere")).err().unwrap().msg;
    assert!(e.contains("is not at") && e.contains("docs/workflow-engine.md"), "{e}");
}
#[test]
fn real_programs_the_pinned_dagu_takes_a_run_once_and_refuses_its_id_again() {
    let Ok(bin) = std::env::var("HERDR_COOKER_DAGU") else { eprintln!("skipped: HERDR_COOKER_REAL=1 and HERDR_COOKER_DAGU=<the release's program> run the real engine"); return };
    if std::env::var("HERDR_COOKER_REAL").is_err() { eprintln!("skipped: HERDR_COOKER_REAL=1 runs the real engine"); return; }
    let w = world();
    unsafe { std::env::set_var("HERDR_COOKER_DAGU", &bin) };
    let eng = Dagu::new().unwrap();
    let file = w.base.join("one.yaml");
    std::fs::write(&file, "name: \"real-one\"\ntype: graph\nsteps:\n  - name: a\n    command: /bin/false\n").unwrap();
    assert!(eng.status(&file, "r-real").unwrap().is_none(), "a run nobody made is none, not an error");
    eng.enqueue(&file, "r-real").unwrap();
    let failed = |previous: &str| (0..60).find_map(|_| {
        std::thread::sleep(std::time::Duration::from_millis(100));
        eng.status(&file, "r-real").unwrap().filter(|v| v.status == "failed" && v.steps.first().is_some_and(|s| !s.stdout.is_empty() && s.stdout != previous))
    });
    let initial = failed("").expect("the original run finished");
    assert!(eng.enqueue(&file, "r-real").is_err(), "the engine refuses a run id it has");
    assert!(matches!(eng.retry(&file, "r-real", "absent"), Err(sw::workflow::engine::RetryError::Refused(_))));
    eng.retry(&file, "r-real", "a").expect("the engine acknowledges a retry even when the retried command fails");
    assert!(failed(&initial.steps[0].stdout).is_some(), "the retry really created a new engine attempt");
    // the one scheduler it started is ours to stop
    if let Some(m) = sw::store::files::load_obj(&sw::workflow::root().join("engine/scheduler.json")).unwrap() { unsafe { libc::kill(m["marker"].i("pid") as i32, libc::SIGTERM); } }
}
