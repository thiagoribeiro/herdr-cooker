//! Who typed what into a task's agent or reviewer: you (in the board's chat or with `tell`), the Coordinator, or the
//! board itself (its brief, a review's findings, a word to go on). Each text the board types is kept by its words and
//! the time, so that the conversation read back names who said each thing, in its order (flow/talk.rs). What nobody
//! noted was typed into the program's own box, by you: such a turn is noted too once it is read (flow/typed.rs), with
//! the time the conversation has it and `in`, so that a next agent's brief carries it and it is noted only once.
use super::files::{append_line, dir_of, read_lines};
use crate::clock::now;
use crate::json::*;
use crate::status_words::who::{BOARD, YOU};
use std::path::PathBuf;

/// How much of a text is kept to see that a later text starts with it.
const HEAD: usize = 200;
/// How much of a person's words is kept whole, for the brief of an agent that starts on the task anew
/// (delegate/brief.rs).
const TEXT: usize = 1500;
/// How many of the newest are looked at.
const KEEP: usize = 300;
/// How much later than the conversation has it the board may have noted a text it typed (it notes once herdr has
/// taken it, which can wait for herdr).
const LATE_MS: i64 = 120_000;
/// How much earlier than the conversation has it the board may have typed a text (a program that keeps what is typed
/// while it works writes it down when it takes it). An older text with the same words was somebody else's.
const EARLY_MS: i64 = 300_000;
fn file(id: &str) -> PathBuf { dir_of(id).join("said-by.jsonl") }
fn norm(s: &str) -> String { s.split_whitespace().collect::<Vec<_>>().join(" ") }
fn head(s: &str) -> String { norm(s).chars().take(HEAD).collect() }
/// The whole text, as one number.
pub fn sum(s: &str) -> String { format!("{:016x}", crate::text::fnv(norm(s).as_bytes())) }
#[derive(Clone)]
struct Noted { by: String, head: String, sum: String, at: i64, typed: bool, inbound: bool, text: String }
/// Oldest first.
fn noted(id: &str) -> Vec<Noted> {
    let all = read_lines(&file(id));
    let from = all.len().saturating_sub(KEEP);
    all[from..].iter().map(|e| Noted { by: e.t("by"), head: e.t("head"), sum: e.t("sum"), at: e.i("at"), typed: e.b("typed"), inbound: e.b("in"), text: e.t("text") }).filter(|n| !n.head.is_empty()).collect()
}
/// `whole`: a person's own words, kept whole as well (not their words inside the board's). `inbound`: typed into the
/// program's own box, noted at `at`, when the conversation has it.
fn note(id: &str, by: &str, text: &str, typed: bool, whole: bool, at: i64, inbound: bool) {
    let h = head(text);
    if h.is_empty() { return; }
    let mut e = json!({ "by": by, "head": h, "sum": sum(text), "at": at });
    if typed { e["typed"] = json!(true); }
    if whole { e["text"] = json!(crate::text::cut(text.trim(), TEXT)); }
    if inbound { e["in"] = json!(true); }
    let _ = append_line(&file(id), &e);
}
/// What the human and the Coordinator told the task's agent, oldest first by when the agent had it: (by, words, when).
/// Each text once, in their own words (not inside the board's, as a plan sent back with them); one noted before the
/// words were kept whole is left out.
pub fn people(id: &str) -> Vec<(String, String, i64)> {
    let mut all: Vec<_> = noted(id).into_iter().filter(|n| !n.text.is_empty()).map(|n| (n.by, n.text, n.at)).collect();
    all.sort_by_key(|p| p.2);
    all
}
/// A turn you typed into the agent's own box, read from its conversation (flow/typed.rs): `at` is when the
/// conversation has it. Its `head` and `sum` are of the whole text; only the words kept are cut.
pub fn note_typed(id: &str, text: &str, at: i64) { note(id, YOU, text, false, true, at, true); }
/// The typed turns noted so far, as (when, sum): one is noted once, whoever reads it again.
pub fn imported(id: &str) -> std::collections::HashSet<(i64, String)> { noted(id).into_iter().filter(|n| n.inbound).map(|n| (n.at, n.sum)).collect() }
/// The lines noted from byte `off` on, whole lines only, at most the newest `max` bytes of them (the first line there,
/// which that may cut, left out), and where the next read starts. The file is only appended to: one shorter than `off` (a torn last line
/// dropped) is read on from its end.
pub fn since(id: &str, off: u64, max: u64) -> (Vec<Value>, u64) {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(file(id)) else { return (vec![], 0) };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    if len <= off { return (vec![], len); }
    let from = off.max(len - max.min(len));
    let mut buf = vec![];
    if f.seek(SeekFrom::Start(from)).and_then(|_| f.read_to_end(&mut buf)).is_err() { return (vec![], off); }
    let whole = buf.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
    let rows = buf[..whole].split(|&b| b == b'\n').skip(usize::from(from > off)).filter_map(|l| serde_json::from_slice(l).ok()).collect();
    (rows, from + whole as u64)
}
/// Words a person typed for the task's agent: `by` is "you" or "coordinator".
pub fn note_person(id: &str, by: &str, text: &str) { note(id, by, text, false, true, now(), false); }
/// A person's words, as they go on: to another task (an attempt of it), or inside the board's own words (a plan sent
/// back with them). Whoever typed `typed` for `from` typed `words` for `to`.
pub fn carry(from: &str, typed: &str, to: &str, words: &str) {
    let s = sum(typed);
    if let Some(n) = noted(from).into_iter().rev().find(|n| !n.typed && n.by != BOARD && n.sum == s) { note(to, &n.by, words, false, sum(words) == s, now(), false); }
}
/// Text the board typed into the box of the task's agent or reviewer. Where it starts with what a person typed since
/// the board last typed anything, it is their words on their way in, and stays theirs. A turn typed into the program's
/// own box is not on its way in: it is left out.
pub fn note_board(id: &str, text: &str) {
    let n = norm(text);
    let theirs = noted(id).into_iter().rev().filter(|e| !e.inbound).take_while(|e| !e.typed).find(|e| n.starts_with(e.head.as_str())).map(|e| e.by);
    note(id, theirs.as_deref().unwrap_or(BOARD), text, true, false, now(), false);
}
/// Who typed what was sent to a task's agent or reviewer, read once for a whole conversation.
pub struct Senders { id: String, noted: Vec<Noted> }
pub fn senders(id: &str) -> Senders { Senders { id: id.into(), noted: noted(id).into_iter().filter(|n| n.typed).collect() } }
impl Senders {
    /// Who said each text sent, oldest first as (text, when the conversation has it): "you", "coordinator" or
    /// "board". The texts sent and the texts the board typed are paired in the order both happened: as many pairs as
    /// can be, each of the same words and typed close to when the conversation has it (at most `EARLY_MS` before, a
    /// little after), the closest in time where there is a choice. No text typed once stands for two, so the same
    /// words twice are each their own sender's, and a text paired with none was typed into the program's own box:
    /// yours. Not noted (sent before the board kept this): the board's brief, by the line it starts with
    /// (delegate/rules.rs), else yours.
    pub fn of(&self, sent: &[(&str, i64)]) -> Vec<String> {
        self.pairs(sent).into_iter().zip(sent).map(|(p, (text, _))| p.map_or(self.unnoted(text), |j| self.by(j)).to_string()).collect()
    }
    /// Who typed the noted text `j` of `pairs`.
    pub fn by(&self, j: usize) -> &str { &self.noted[j].by }
    /// Who sent a text nobody noted: the board's brief, by the line it starts with (delegate/rules.rs), else you.
    pub fn unnoted(&self, text: &str) -> &'static str { if head(text).starts_with(&format!("Work board task {},", self.id)) { BOARD } else { YOU } }
    /// For each text sent, the noted one it pairs with (as `of` says), or None.
    pub fn pairs(&self, sent: &[(&str, i64)]) -> Vec<Option<usize>> {
        let (n, m) = (sent.len(), self.noted.len());
        let sums: Vec<String> = sent.iter().map(|(t, _)| sum(t)).collect();
        // What pairing message i with typed text j costs (how far apart in time), or None where they cannot pair.
        let cost = |i: usize, j: usize| -> Option<i64> {
            let (e, at) = (&self.noted[j], sent[i].1);
            if e.sum != sums[i] { return None; }
            if at <= 0 { return Some((m - j) as i64); } // no time said: the newest
            (e.at <= at + LATE_MS && e.at >= at - EARLY_MS).then(|| (e.at - at).abs())
        };
        // best[i][j]: the most pairs, then the least cost, among the first i texts sent and the first j typed.
        let mut best = vec![vec![(0usize, 0i64); m + 1]; n + 1];
        let better = |a: (usize, i64), b: (usize, i64)| if a.0 != b.0 { a.0 > b.0 } else { a.1 < b.1 };
        for i in 1..=n { for j in 1..=m {
            let mut b = if better(best[i - 1][j], best[i][j - 1]) { best[i - 1][j] } else { best[i][j - 1] };
            if let Some(c) = cost(i - 1, j - 1) { let p = (best[i - 1][j - 1].0 + 1, best[i - 1][j - 1].1 + c); if better(p, b) { b = p; } }
            best[i][j] = b;
        } }
        let mut by: Vec<Option<usize>> = vec![None; n];
        let (mut i, mut j) = (n, m);
        while i > 0 && j > 0 {
            let paired = cost(i - 1, j - 1).map(|c| (best[i - 1][j - 1].0 + 1, best[i - 1][j - 1].1 + c) == best[i][j]).unwrap_or(false);
            if paired { by[i - 1] = Some(j - 1); i -= 1; j -= 1; }
            else if best[i - 1][j] == best[i][j] { i -= 1; } else { j -= 1; }
        }
        by
    }
}
