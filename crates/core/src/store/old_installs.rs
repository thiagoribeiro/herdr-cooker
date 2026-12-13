//! Older installs found on this machine, their files taken over by the first run (flow/take_over.rs does the rest):
//! the old herdr-board 0.2 kept its projects in ~/.herdr-board, which herdr-board 1.x made its home folder, so they
//! are set aside whole (old_installs/legacy.rs); herdr-superwork, an earlier working title, kept everything in
//! ~/.herdr-superwork, which becomes ~/.herdr-cooker (old_installs/superwork.rs); and herdr-board 1.x's ~/.herdr-board
//! becomes ~/.herdr-cooker too (old_installs/board.rs). docs/old-installs.md has the story.
pub mod board;
pub mod legacy;
pub mod program;
pub mod superwork;

use super::files::{marker, marker_alive, read_json};
use super::move_home::{move_plan, Env};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The plugin's id in herdr, and the one herdr-superwork had.
pub const ID: &str = crate::brand::NAME;
pub const OLD_ID: &str = "herdr-superwork";
/// The name herdr-board went by: its 1.x plugin's id and home folder, and the old 0.2's settings and state folders.
pub const BOARD_ID: &str = crate::brand::OLD_NAME;

/// Where everything is, for one home folder and one environment (the tests give their own).
#[derive(Clone, Debug)]
pub struct Places {
    /// The user's home folder.
    pub home: PathBuf,
    /// This version's home folder: ~/.herdr-cooker.
    pub to: PathBuf,
    /// herdr-board's (1.x, and the old 0.2's projects root): ~/.herdr-board.
    pub board: PathBuf,
    /// herdr-superwork's: ~/.herdr-superwork.
    pub superwork: PathBuf,
    /// The old herdr-board 0.2's own settings: ~/.config/herdr-board (it never followed XDG_CONFIG_HOME).
    pub old_config: PathBuf,
    /// herdr's config.toml, and the folders herdr keeps each plugin's config and state in.
    pub herdr_config: PathBuf,
    pub plugin_config: PathBuf,
    pub plugin_state: PathBuf,
}
pub fn places(home: &Path, env: &Env) -> Places {
    let get = |k: &str| env.get(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let herdr_config = get("HERDR_CONFIG_PATH").unwrap_or_else(|| get("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")).join("herdr").join("config.toml"));
    let herdr_dir = herdr_config.parent().map(Path::to_path_buf).unwrap_or_default();
    let state = get("XDG_STATE_HOME").unwrap_or_else(|| home.join(".local").join("state"));
    Places {
        home: home.to_path_buf(),
        to: move_plan(home, env).home,
        superwork: get("HERDR_SUPERWORK_HOME").unwrap_or_else(|| home.join(".herdr-superwork")),
        board: home.join(format!(".{BOARD_ID}")),
        old_config: home.join(".config").join(BOARD_ID),
        plugin_config: herdr_dir.join("plugins").join("config"),
        plugin_state: state.join("herdr").join("plugins"),
        herdr_config,
    }
}
/// `<path>-legacy`, or `-legacy-2`… when that is taken: where something of the old version is set aside.
pub fn legacy_name(p: &Path) -> PathBuf {
    let at = |n: usize| PathBuf::from(format!("{}-legacy{}", p.display(), if n < 2 { String::new() } else { format!("-{n}") }));
    (1..).map(at).find(|f| std::fs::symlink_metadata(f).is_err()).expect("a free name")
}

/// A lock file beside the home folder (inside it, it would move with it), held while its value lives. A dead holder's
/// is taken over; a live one's is waited for `wait_ms`, then None.
pub struct Lock(PathBuf);
impl Lock {
    pub fn take(file: PathBuf, wait_ms: i64) -> Option<Lock> {
        let until = crate::clock::now() + wait_ms;
        loop {
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&file) {
                Ok(mut f) => { let _ = std::io::Write::write_all(&mut f, serde_json::to_string(&marker()).unwrap_or_default().as_bytes()); return Some(Lock(file)); }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    if !marker_alive(&read_json(&file).unwrap_or(Value::Null)) { let _ = std::fs::remove_file(&file); continue; }
                    if crate::clock::now() >= until { return None; }
                    crate::clock::sleep_ms(20);
                }
                Err(_) => return None,
            }
        }
    }
    pub fn beside(p: &Places, what: &str, wait_ms: i64) -> Option<Lock> { Lock::take(PathBuf::from(format!("{}.{what}.lock", p.to.display())), wait_ms) }
}
impl Drop for Lock { fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); } }
/// What `take_files` did: the old projects set aside, herdr-superwork's folder and herdr-board's taken over.
#[derive(Default, Debug)]
pub struct Taken { pub aside: legacy::Aside, pub superwork: superwork::Took, pub board: superwork::Took }
/// The files of the older installs, by one mover at a time: the old 0.2 projects set aside first (out of
/// ~/.herdr-board), then herdr-superwork's folder and herdr-board's moved into this version's. Another mover still at it
/// after `wait_ms`, or the old projects still in the way: the folders are used where they are, this time (`busy`).
pub fn take_files(p: &Places, wait_ms: i64, swap: &dyn Fn(&Path, &Path) -> bool) -> Taken {
    if !legacy::due(p) && !superwork::due(p) && !board::due(p) { return Default::default(); }
    let busy = |p: &Places| Taken { superwork: superwork::Took { busy: superwork::due(p), ..Default::default() }, board: superwork::Took { busy: board::due(p), ..Default::default() }, ..Default::default() };
    let Some(_held) = Lock::beside(p, "moving", wait_ms) else { return busy(p) };
    let aside = legacy::set_aside(p, wait_ms);
    if aside.busy { return Taken { aside, ..busy(p) }; }
    let superwork = superwork::take_home(p, swap);
    let board = board::take_home(p, swap);
    Taken { aside, superwork, board }
}
