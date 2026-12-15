//! A decision turn: the turn the board's `Board decision:` message started, found as an autopilot wake's turn is
//! (autopilot/turn.rs): the caller's pane is that coordinator's, the message went in at rest, it is the last one typed,
//! and the run has not finished a turn since. A pane herdr gave to another program never inherits it: the turn is
//! known by the run and its turn count, not by the pane.
use super::co::Co;
use super::state::get;
use crate::autopilot::turn::in_that_turn;
use crate::json::*;

/// The decision turn it is in now (`{ id, keys, at, mark }`), if it is in one: not one the pass has seen end (herdr leaves
/// `completion_seq` out of a turn the human types straight into the terminal, so the turn's end is latched, as autopilot's).
pub fn decision_turn(co: &Co) -> Option<Obj> {
    let c = get(co)?;
    let d = c.o("decision")?;
    (d.b("id") && !d.b("ended") && d.s("id") == c.s("typedId") && c.at("mark").b("rest") && in_that_turn(&c, &co.socket)).then(|| d.clone())
}
/// Has the turn that began at `mark` (the run and its turn count when its words went in) ended: the run is another, or it is
/// at rest with a turn finished since? `look`: `autopilot::tick::seen`.
pub fn turn_ended(mark: &Value, c: &Obj, look: &Option<(bool, Value)>) -> bool {
    c.i("startedAt") != mark.i("run") || look.as_ref().is_some_and(|(rest, seq)| *rest && !seq.is_null() && seq != mark.at("seq"))
}
