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
/// The lines of `file` from byte `off` on, at most its newest `max` bytes, whole lines only: each value handed to
/// `keep`, a line that is no JSON counted. Where the next read starts, and how many lines could not be read. A start
/// inside a line (`off`, or where `max` put it) begins at the next line; a file shorter than `off` is read on from its
/// end. The file is read once, from there.
pub fn read_from(file: &Path, off: u64, max: u64, keep: &mut dyn FnMut(Value)) -> (u64, usize) {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut h) = fs::File::open(file) else { return (off, 0) };
    let len = h.metadata().map(|m| m.len()).unwrap_or(0);
    if len <= off { return (len, 0); }
    let from = off.max(len - max.min(len));
    let start = from.saturating_sub(1); // the byte before: a newline when `from` starts a line
    let mut buf = vec![];
    if h.seek(SeekFrom::Start(start)).and_then(|_| h.read_to_end(&mut buf)).is_err() { return (off, 0); }
    let first = match (from, buf.iter().position(|&b| b == b'\n')) { (0, _) => 0, (_, Some(i)) => i + 1, (_, None) => return (off, 0) };
    let whole = buf.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1).max(first);
    let mut bad = 0;
    for l in buf[first..whole].split(|&b| b == b'\n').filter(|l| !l.iter().all(|b| b.is_ascii_whitespace())) {
        match serde_json::from_slice::<Value>(l) { Ok(v) => keep(v), _ => bad += 1 }
    }
    (start + whole as u64, bad)
}
