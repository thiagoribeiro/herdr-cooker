//! Whole frames of the board, drawn by the terminal drawer into cells at sizes from 10×8 to 200×60, each with the list,
//! the task beside it, the whole task, the ? menu, a draft, an answer to the next task that needs you and the cards' view
//! (in colour too, view/card.rs; under 40 columns or 12 lines it is the compact list): compared with
//! the frames kept in tests/frames/ (written there when missing, or again with UPDATE_FRAMES=1). With colour, each
//! cell's colour is kept too, as a letter per colour with a legend. Every frame holds to the rules that need no picture: no line over the width, the hint line last.
use crate::common;
use common::fixtures::fixture_rows;
use common::*;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;
use sw::board::data::Data;
use sw::board::keys::Press;
use sw::board::state::{Ctx, State};
use sw::board::theme::Theme;
use sw::board::update::{list::relist, update, Event};

const SIZES: [(u16, u16); 10] = [(10, 8), (20, 10), (30, 12), (40, 16), (60, 20), (80, 24), (100, 30), (120, 40), (160, 50), (200, 60)];
const NOW: i64 = 1_790_000_000_000;

fn board(w: &World) -> State {
    let id = w.add("Max length for task titles");
    let rows = fixture_rows(&task(&id), NOW);
    let items = rows.iter().map(|(_, r)| std::sync::Arc::new(r.clone())).collect();
    let data = Data { items, loaded: true, session: "default".into(), repo: "proj".into(), repo_root: w.root_str(), ..Default::default() };
    let mut s = State::new(Ctx { cwd: w.root_str(), ..Default::default() }, data);
    s.now = NOW; s.sel = "proj/5".into();
    relist(&mut s);
    s
}
fn key(s: &mut State, k: &str) { let p = if k.chars().count() == 1 { Press::char(k.chars().next().unwrap()) } else { Press::chord(k) }; update(s, Event::Key(p)); s.now = NOW; }
fn draw(s: &mut State, t: &Theme, w: u16, h: u16) -> Buffer {
    let lines = sw::board::view::screen(s, t, w as usize, h as usize).lines;
    let mut buf = Buffer::empty(Rect::new(0, 0, w, h));
    sw::board::run::draw::draw(t, &lines, &mut buf);
    buf
}
fn cells(buf: &Buffer) -> Vec<String> { let a = buf.area; (0..a.height).map(|y| (0..a.width).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>().trim_end().to_string()).collect() }
/// Each cell's colour as a letter (`.` the terminal's own), and the legend of what each letter is.
fn colours(buf: &Buffer) -> String {
    let a = buf.area;
    let mut seen: Vec<String> = vec![];
    let mut out = vec![];
    for y in 0..a.height {
        let mut l = String::new();
        for x in 0..a.width {
            let c = &buf[(x, y)];
            let name = match (c.fg, c.bg) { (Color::Reset, Color::Reset) => String::new(), (f, b) => format!("{f:?}{}", if b == Color::Reset { String::new() } else { format!(" on {b:?}") }) };
            if name.is_empty() { l.push('.'); continue; }
            let n = seen.iter().position(|s| *s == name).unwrap_or_else(|| { seen.push(name.clone()); seen.len() - 1 });
            l.push(char::from_u32('a' as u32 + n as u32 % 26).unwrap());
        }
        out.push(l.trim_end_matches('.').to_string());
    }
    let legend: Vec<String> = seen.iter().enumerate().map(|(n, s)| format!("{} {s}", char::from_u32('a' as u32 + n as u32 % 26).unwrap())).collect();
    format!("{}\n--\n{}\n", legend.join("\n"), out.join("\n"))
}
fn same(file: &str, got: &str) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/frames").join(file);
    let want = std::fs::read_to_string(&path).unwrap_or_default();
    if want.is_empty() || std::env::var("UPDATE_FRAMES").is_ok() { std::fs::create_dir_all(path.parent().unwrap()).unwrap(); std::fs::write(&path, got).unwrap(); return; }
    if want != got {
        let at = want.lines().zip(got.lines()).position(|(a, b)| a != b).unwrap_or(0);
        panic!("{file} is not the frame kept in tests/frames (UPDATE_FRAMES=1 writes it again). First change at line {}:\n kept: {:?}\n  now: {:?}", at + 1, want.lines().nth(at).unwrap_or(""), got.lines().nth(at).unwrap_or(""));
    }
}

#[test]
fn frames_at_every_size_with_and_without_colour() {
    let w = world();
    sw::clock::set(Some(NOW));
    let plain = Theme::default_dark(true);
    let coloured = Theme::default_dark(false);
    for (wd, ht) in SIZES {
        let mut text = String::new();
        for (part, keys) in [("the list", vec![]), ("the task beside it", vec!["alt+p"]), ("the whole task", vec!["alt+t"]), ("the ? menu", vec!["?"]), ("a draft", vec!["H", "e", "l", "l", "o", " ", "日", "本", " ", "🚀"]), ("the next that needs you, answered", vec!["ctrl+q", "K", "e", "e", "p"]), ("the cards", vec!["alt+v"])] {
            let mut s = board(&w);
            for k in &keys { key(&mut s, k); }
            let buf = draw(&mut s, &plain, wd, ht);
            let lines = cells(&buf);
            assert_eq!(lines.len(), ht as usize);
            for l in &lines { assert!(sw::text::width(l) <= wd as usize, "{wd}×{ht} {part}: {l:?}"); }
            text.push_str(&format!("== {part}\n{}\n", lines.join("\n")));
            for y in 0..ht { for x in 0..wd { assert_eq!(buf[(x, y)].fg, Color::Reset, "no colour without colour"); } }
        }
        same(&format!("{wd}x{ht}.txt"), &text);
        let mut s = board(&w);
        same(&format!("{wd}x{ht}.colour.txt"), &colours(&draw(&mut s, &coloured, wd, ht)));
        let mut s = board(&w); key(&mut s, "alt+v");
        same(&format!("{wd}x{ht}.cards.colour.txt"), &colours(&draw(&mut s, &coloured, wd, ht)));
    }
    sw::clock::set(None);
}

/// A run waiting for a person, one that is not known, one that failed: what the loader reads (workflow/runs.rs), so the screen is drawn from data alone.
fn flows_board(w: &World, at: (&str, &str)) -> State {
    let mut s = board(w);
    let step = |name: &str, dep: &[&str], cooker: &str, engine: &str, blocked: Option<&str>| serde_json::json!({ "step": name, "depends": dep, "cooker": cooker, "engine": engine, "blocked": blocked, "retry": cooker == "failed", "attempt": 1 });
    let attempt = |name: &str, role: &str, status: &str, model: &str| serde_json::json!({ "step": name, "role": role, "round": 0, "attempt": 1, "status": status, "outcome": "approved", "model": model, "created_at": 1_000, "updated_at": 125_000, "usage": null,
        "outputs": [{ "name": format!("{name}.md"), "sha": "sha256:83681aa5ed3f1d11" }], "session": "proj/9" });
    s.data.flows = vec![
        serde_json::json!({ "run": "r2", "workflow": "tdd", "state": "unknown", "why": "the engine cannot be asked", "round": 0, "steps": [], "attempts": [], "actions": ["cancel"], "definition": "sha256:dcc50128e6aa", "policy": "sha256:4f4e36ca14bb", "unit": { "branch": "cooker/wf-r2" } }),
        serde_json::json!({ "run": "r1", "workflow": "tdd", "state": "waiting_human", "round": 0, "evidence": null, "definition": "sha256:dcc50128e6aa", "policy": "sha256:4f4e36ca14bb", "unit": { "branch": "cooker/wf-r1" },
            "actions": ["approve", "push-back", "reject", "cancel"], "target": { "round": 0, "attempt": 1, "seen": "0123456789abcdef" },
            "steps": [step("implement", &[], "approved", "succeeded", None), step("review", &["implement"], "approved", "succeeded", None), step("human", &["review"], "waiting", "waiting", Some("waiting for you")), step("verify", &["human"], "", "", Some("waits for human (waiting)"))],
            "attempts": [attempt("implement", "implement", "completed", "claude/opus"), attempt("review", "review", "completed", "claude/haiku")] }),
    ];
    s.data.flow_choices = serde_json::json!([{ "name": "tdd", "from": "global", "hash": "sha256:dcc50128e6aa", "steps": ["implement", "review", "human", "verify"], "run": "tdd-1", "policies": ["sha256:4f4e36ca14bb"] }]);
    s.flows = Some(sw::board::state::Flows { run: at.0.into(), step: at.1.into(), ..Default::default() });
    s
}
#[test]
fn the_workflows_screen_at_some_sizes_with_the_start_row_a_run_waiting_for_you_and_a_step_opened() {
    let w = world();
    sw::clock::set(Some(NOW));
    let (plain, coloured) = (Theme::default_dark(true), Theme::default_dark(false));
    for (wd, ht) in [(40u16, 16u16), (80, 24), (120, 40)] {
        let mut text = String::new();
        for (part, at) in [("the start row", ("", "")), ("a run", ("r1", "")), ("a step", ("r1", "review")), ("a run that is not known", ("r2", ""))] {
            let mut s = flows_board(&w, at);
            let lines = cells(&draw(&mut s, &plain, wd, ht));
            assert_eq!(lines.len(), ht as usize);
            for l in &lines { assert!(sw::text::width(l) <= wd as usize, "{wd}×{ht} {part}: {l:?}"); }
            text.push_str(&format!("== {part}\n{}\n", lines.join("\n")));
        }
        same(&format!("flows.{wd}x{ht}.txt"), &text);
        let mut s = flows_board(&w, ("r1", "review"));
        same(&format!("flows.{wd}x{ht}.colour.txt"), &colours(&draw(&mut s, &coloured, wd, ht)));
    }
    sw::clock::set(None);
}
