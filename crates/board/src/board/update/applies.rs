//! Whether a key does something right now, and in what words: the one decision the ? menu, the key handler, the mouse
//! and the web board's More list all read. A contextual key is what resolve.rs says it does; every other key has its
//! gate here, beside its words, and the command that does the same where there is one.
use super::resolve::{fill, resolve};
use crate::board::keys::K;
use crate::board::state::{State, Whose};
use crate::json::*;

/// A key's line: what it does now, and the command that does the same from here (None: none does).
#[derive(Clone, Debug, PartialEq)]
pub struct Line { pub words: String, pub cli: Option<String> }
/// Your own settings, as the menu offers them on a task.
pub const MINE: &str = "your own settings: what every task starts from";
fn of(words: impl Into<String>, cli: Option<String>) -> Option<Line> { Some(Line { words: words.into(), cli }) }

/// Key `k`'s line for the row `r` right now; None where it does nothing.
pub fn line(s: &State, k: K, r: Option<&Obj>) -> Option<Line> {
    // On the workflows screen the keys that act on a task do not: the ones that act on a run say so, the rest do nothing.
    if s.flows.is_some() { return super::flows::words(s, k).map(|w| Line { words: w, cli: None }); }
    // A key resolve.rs answers is its action's; one it answers nothing for has no arm below either.
    if let Some(a) = resolve(s, k, r) { return a.listed().then(|| Line { words: a.words(), cli: a.case().1.and_then(|c| fill(s, k, c, r)) }); }
    if r.is_none() { if let Some(w) = super::pilot::menu_label(s, k) { return of(w, None); } } // a coordinator's row
    let next_scope = super::remotes::scope_next(s);
    match k {
        K::Delegate => r.filter(|r| !r.b("archivedAt")).and_then(|_| of("put an agent on this task", fill(s, k, "task", r))),
        K::NextAttempt => r.filter(|r| super::actions::choosing(s, r)).and_then(|_| of("move to this task's next attempt", None)),
        K::NextNeeds => s.items.iter().any(|r| super::needs::waits(r)).then(|| Line { words: "the next task that needs you: answer it".into(), cli: None }),
        K::OpenLink => r.and_then(super::link::of).and_then(|(what, _)| of(format!("open its {what} in the browser"), None)),
        K::Diff => r.and_then(|_| of("its change in your diff tool, beside the board", None)),
        K::Settings => match (&s.editing, r) {
            (Some(e), _) if e.whose.mine() => of("back from your settings", None),
            (Some(_), _) => of("back from this task's settings", None),
            (None, Some(_)) => of("this task's settings: see and change each one", fill(s, k, "task", r)),
            (None, None) => of(match super::edit::whose_here(s) { Ok(Whose::Repo(repo)) => format!("your settings for {}: what its tasks start from", crate::shown::words::repo_label(&repo)), Ok(_) => MINE.into(), Err(why) => why }, None),
        },
        K::Undo => if s.draft_away.is_some() { of("undo: bring back what you typed", None) } else if s.archive_undo.is_some() { of("undo the archive", None) } else { None },
        K::Find => of("find: show only the tasks that match", None),
        K::Free => s.held.as_ref().filter(|h| !s.guest && !h.by.is_empty()).and_then(|_| of("end the remote view that holds this pane at another size", None)),
        K::Close => of("twice: close the board", None),
        K::ChatMessage => crate::board::view::chat::chat_said(s, r).then(|| Line { words: format!("{} the chat's latest message", if s.chat_open { "hide" } else { "show" }), cli: None }),
        K::ChatScrollUp => s.chat_open.then(|| Line { words: "scroll the chat's message up".into(), cli: None }),
        K::ChatScrollDown => s.chat_open.then(|| Line { words: "scroll the chat's message down".into(), cli: None }),
        K::Side => of(format!("{} the side panel: this task, beside the list", if s.side { "hide" } else { "show" }), None),
        K::Cards => of(if s.cards { "back to the compact list" } else { "the tasks as cards: what each does, who is on it, what is next" }, None),
        K::Panel => of(if s.full { "back to the list" } else { "show the whole task, full screen" }, None),
        K::Flows => of("the workflows: start one, and see and drive its runs", fill(s, k, "list", r)),
        K::ArchiveView => of(format!("{} the archive", if s.archive_view { "hide" } else { "show" }), (!s.archive_view).then(|| fill(s, k, "open", r)).flatten()),
        K::ByRepo => of(if s.by_machine { "group by status" } else if s.by_repo { "group by machine: each machine's tasks under its name" } else { "group by repo: see which repo each task is in" }, None),
        K::AllDone => of(if s.all_done { "hide the done tasks" } else { "show all done" }, None),
        K::Scope => {
            let to = if super::remotes::seeks(s) { "look for other machines".to_string() } else if next_scope.is_empty() { "show this machine's tasks only".to_string() } else if next_scope == "*" { "show every machine's tasks".into() } else { format!("show only {next_scope}'s tasks") };
            let now = if s.scope.is_empty() { "this machine".to_string() } else if s.scope == "*" { "every machine".into() } else { format!("only {}", s.scope) };
            of(format!("{to} (now: {now})"), None)
        }
        _ => None,
    }
}
/// The keys whose chords the text box also edits with: they give way to it where they do nothing.
fn shares_text_chord(k: K) -> bool { matches!(k, K::NextAttempt | K::Free) }
/// Whether a key is the board's right now; otherwise it goes to the text box.
pub fn on(s: &State, k: K, r: Option<&Obj>) -> bool { !shares_text_chord(k) || line(s, k, r).is_some() }
