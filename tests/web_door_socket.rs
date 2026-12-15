//! The front door's loop does not write the process environment: the herdr the web UI shows is kept in the loop, told to
//! the rest of the process (`show_socket`) and handed to the herdr a command starts through that child's own environment.
//! It follows the web UI to another socket, and a socket named by the caller still wins.
use crate::common;
use common::*;
use serde_json::json;
use std::rc::Rc;
use sw::herdr::cli::{current_socket, launch, show_socket};
use sw::webui::door_loop::DoorLoop;

/// herdr with the web UI plugin in its list, and that plugin's config folder.
struct WithPlugin { inner: Rc<common::herdr::FakeHerdr>, dir: String }
impl sw::herdr::cli::Fake for WithPlugin {
    fn run(&self, args: &[String], input: &str) -> sw::herdr::cli::Ran {
        if args.first().map(|a| a.as_str()) != Some("plugin") { return self.inner.run(args, input); }
        let out = if args.get(1).map(|a| a.as_str()) == Some("list") { json!({ "plugins": [{ "plugin_id": "devswha.herdr-web-ui", "version": "0.4.8" }] }).to_string() } else { format!("{}\n", self.dir) };
        sw::herdr::cli::Ran { status: 0, stdout: out, stderr: String::new() }
    }
}
fn env_of(dir: &std::path::Path, socket: &str) { std::fs::write(dir.join(".env"), format!("PORT=8100\nHERDR_SOCKET_PATH={socket}\n")).unwrap(); }

#[test]
fn real_programs_the_door_shows_the_socket_of_the_web_ui_without_touching_the_environment_and_a_started_herdr_gets_it() {
    let w = world();
    let own = std::env::var("HERDR_SOCKET_PATH").unwrap();
    let dir = w.base.join("webui-config");
    std::fs::create_dir_all(&dir).unwrap();
    sw::herdr::cli::set_fake(Some(Rc::new(WithPlugin { inner: w.fake.clone(), dir: dir.display().to_string() })));
    // (a free port to open on: the first one it would ask for may be a real board's)
    let free = { let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); l.local_addr().unwrap().port() };
    sw::store::files::write_json(&sw::webui::keep::door_file(), &json!({ "port": free })).unwrap();
    let mut door = DoorLoop::new();
    assert_eq!(current_socket(), own);
    // the web UI shows one herdr: the board shows it, and this process's environment is as it was
    env_of(&dir, "/tmp/web-a/herdr.sock");
    door.tick();
    assert_eq!(door.port(), Some(free));
    assert_eq!(current_socket(), "/tmp/web-a/herdr.sock");
    assert_eq!(std::env::var("HERDR_SOCKET_PATH").unwrap(), own, "tick wrote the process environment");
    // it moves to another herdr: the next look follows it
    env_of(&dir, "/tmp/web-b/herdr.sock");
    door.tick();
    assert_eq!(current_socket(), "/tmp/web-b/herdr.sock");
    door.stop();
    // a herdr that is started gets it through its own environment; a socket named by the caller wins
    // …and so does a loose job the page server starts (the web board's actions run as such)
    let envs = |c: &std::process::Command| c.get_envs().find(|(k, _)| *k == "HERDR_SOCKET_PATH").and_then(|(_, v)| v.map(|v| v.to_string_lossy().into_owned()));
    assert_eq!(envs(&sw::housekeeping::loose(&["version"])), Some("/tmp/web-b/herdr.sock".into()));
    sw::herdr::cli::set_fake(None);
    let bin = w.base.join("herdr-says");
    std::fs::write(&bin, "#!/bin/sh\necho \"$HERDR_SOCKET_PATH\"\n").unwrap();
    { use std::os::unix::fs::PermissionsExt; std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap(); }
    unsafe { std::env::set_var("HERDR_BIN_PATH", &bin) };
    let said = |s: Option<&str>| launch(s, &[], "", 5000).unwrap().stdout.trim().to_string();
    assert_eq!(said(None), "/tmp/web-b/herdr.sock");
    assert_eq!(said(Some("/tmp/named.sock")), "/tmp/named.sock");
    show_socket("");
    assert_eq!(said(None), own, "with none shown the child has the environment's");
    assert_eq!(std::env::var("HERDR_SOCKET_PATH").unwrap(), own);
    assert_eq!(envs(&sw::housekeeping::loose(&["version"])), None);
}

#[test]
fn a_reloaded_board_keeps_its_screen_once_and_the_variable_is_not_left_to_what_it_starts() {
    let _w = world();
    let kept = sw::board::run::term::KEPT;
    unsafe { std::env::set_var(kept, "1") };
    sw::board::run::term::take_kept();
    assert!(std::env::var_os(kept).is_none());
    assert!(sw::board::run::term::screen_kept(), "the first enter draws over the old frame");
    assert!(!sw::board::run::term::screen_kept(), "a later enter takes the screen again");
    sw::board::run::term::take_kept();
    assert!(!sw::board::run::term::screen_kept(), "not reloaded: the screen is taken");
}
