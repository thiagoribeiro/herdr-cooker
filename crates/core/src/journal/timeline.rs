//! A task's timeline for its panel: the journal's events of the kinds a person follows (a turn's start and end, a turn
//! you typed, a check, a commit, a state, an error, a hand-over, an approval, a question), read from the journal itself
//! (no second record). One index per process, kept up to date with only the bytes added since the last look; a file is
//! known by its inode, so a rotation reads nothing twice. Its first load reads at most the newest `FIRST_LOAD` bytes,
//! and each task keeps its newest `PER_TASK` events: what is left out is said (`cut`).
use crate::json::*;
use std::collections::{HashMap, VecDeque};
use std::os::unix::fs::MetadataExt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};

const FIRST_LOAD: u64 = 16 << 20;
const PER_TASK: usize = 200;
/// The kinds shown; tokens and the Watcher's own calls are not.
const KINDS: [&str; 13] = ["agent.started", "agent.turn_ended", "human.intervened", "check.completed", "agent.committed", "task.state_changed",
    "agent.error", "task.error", "agent.fallback", "plan.approved", "human.approved", "decision.requested", "review.completed"];

#[derive(Default)]
struct Index { dir: std::path::PathBuf, read: HashMap<(u64, u64), u64>, tasks: HashMap<String, (VecDeque<Value>, bool)> }
static INDEX: LazyLock<Mutex<Index>> = LazyLock::new(Default::default);
static BYTES: AtomicU64 = AtomicU64::new(0);
/// How many bytes of the journal this process has read for timelines (for the tests).
pub fn bytes_read() -> u64 { BYTES.load(Ordering::Relaxed) }

/// When an event happened: a turn you typed, when you typed it (`at`), not when the board read it; any other, when it
/// was written.
pub fn when(e: &Value) -> i64 { if e.s("eventType") == "human.intervened" && e.b("at") { e.i("at") } else { e.i("occurredAt") } }
/// A task's newest `n` events, oldest first by when each happened (processes write in their own order), each as `f`
/// makes it, and whether older events were left out. None: the journal is off (`board.journal`).
pub fn of<T>(id: &str, n: usize, f: impl Fn(&Value) -> T) -> Option<(Vec<T>, bool)> {
    if !super::on() { return None; }
    let mut ix = INDEX.lock().unwrap();
    refresh(&mut ix);
    let Some((list, cut)) = ix.tasks.get(id) else { return Some((vec![], false)) };
    Some((list.range(list.len().saturating_sub(n)..).map(f).collect(), *cut || list.len() > n))
}
fn refresh(ix: &mut Index) {
    let files: Vec<_> = super::files().into_iter().filter_map(|f| std::fs::metadata(&f).ok().map(|m| (f, (m.dev(), m.ino()), m.len()))).collect();
    // The journal deleted (none of the files read is there any more, or one is shorter than what was read of it), or
    // another board's journal: all is read anew.
    let gone = !ix.read.is_empty() && !files.iter().any(|(_, k, _)| ix.read.contains_key(k));
    if gone || ix.dir != super::dir() || files.iter().any(|(_, k, len)| ix.read.get(k).is_some_and(|r| r > len)) { *ix = Index { dir: super::dir(), ..Default::default() }; }
    let first = ix.read.is_empty();
    let mut budget = FIRST_LOAD;
    // On the first load the newest files come first in the budget; the rest are taken as read.
    let mut starts: Vec<u64> = files.iter().rev().map(|(_, k, len)| match ix.read.get(k) {
        Some(r) => *r,
        None if first => { let from = len.saturating_sub(budget); budget = budget.saturating_sub(*len); from }
        None => 0,
    }).collect();
    starts.reverse();
    let skipped = first && starts.iter().any(|s| *s > 0);
    let tasks = &mut ix.tasks;
    let mut read = HashMap::new();
    for ((f, k, len), from) in files.iter().zip(starts) {
        if from < *len {
            BYTES.fetch_add(len - from, Ordering::Relaxed);
            let (to, _) = super::read_from(f, from, u64::MAX, &mut |e| if KINDS.contains(&e.s("eventType")) && e.b("taskId") {
                let (list, cut) = tasks.entry(e.t("taskId")).or_default();
                // In the order they happened: almost always at the end.
                let at = list.iter().rposition(|x| when(x) <= when(&e)).map_or(0, |i| i + 1);
                list.insert(at, e);
                if list.len() > PER_TASK { list.pop_front(); *cut = true; }
            });
            read.insert(*k, to);
        } else { read.insert(*k, from); }
    }
    if skipped { for (_, cut) in tasks.values_mut() { *cut = true; } }
    ix.read = read;
}
