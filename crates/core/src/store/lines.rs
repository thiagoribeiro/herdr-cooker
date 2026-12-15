//! JSON Lines files: one value a line, read line by line so that a bad line costs only itself, and appended to on a line
//! of their own. A position is the index of a physical line (a piece between `\n`s, blank and bad ones counted).
use super::durable::keep_evidence;
use crate::err::Res;
use crate::json::*;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::FileExt;
use std::path::Path;

/// A file as lines. `rows`: each valid one with its position. `end`: the position after the last line that ends in a
/// newline; a last line without one (cut short, or still being written) is at `end`, and counts for nothing before it
/// is ended. `bad`: the positions of lines that are not JSON (each kept as evidence).
#[derive(Default)]
pub struct Rows { pub rows: Vec<(usize, Value)>, pub end: usize, pub bad: Vec<usize> }
pub fn read_rows(file: &Path) -> Rows {
    let Ok(bytes) = fs::read(file) else { return Rows::default() };
    let mut out = Rows::default();
    for (at, line) in bytes.split(|b| *b == b'\n').enumerate() {
        out.end = at; // the piece after the last newline is the one at `end`
        if line.iter().all(|b| b.is_ascii_whitespace()) { continue; }
        match serde_json::from_slice(line) { Ok(v) => out.rows.push((at, v)), Err(_) => { keep_evidence(file, line); out.bad.push(at); } }
    }
    out
}
/// One JSON value a line; the valid ones of a file with bad lines, none for a file that cannot be read.
pub fn read_lines(file: &Path) -> Vec<Value> { read_rows(file).rows.into_iter().map(|(_, v)| v).collect() }
/// A line added at the end: on a line of its own even when the file ends in a cut-short one.
pub fn append_line(file: &Path, value: &Value) -> Res<()> {
    if let Some(d) = file.parent() { fs::create_dir_all(d)?; }
    let mut line = serde_json::to_string(&tidy(value.clone()))?;
    line.push('\n');
    let mut f = OpenOptions::new().read(true).append(true).create(true).open(file)?;
    let len = f.metadata()?.len();
    let mut last = [b'\n'];
    if len > 0 { f.read_exact_at(&mut last, len - 1)?; }
    if last[0] != b'\n' { line.insert(0, '\n'); }
    f.write_all(line.as_bytes())?;
    Ok(())
}
