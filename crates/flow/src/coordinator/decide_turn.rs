//! A decision turn: the turn the board's `Board decision:` message started, found as an autopilot wake's turn is
//! (autopilot/turn.rs): the caller's pane is that coordinator's, the message went in at rest, it is the last one typed,
//! and the run has not finished a turn since. A pane herdr gave to another program never inherits it: the turn is
//! known by the run and its turn count, not by the pane.
use super::co::Co;
use super::state::get;
use crate::autopilot::turn::in_that_turn;
use crate::json::*;

/// The decision turn it is in now (`{ id, keys, at }`), if it is in one.
pub fn decision_turn(co: &Co) -> Option<Obj> {
    let c = get(co)?;
    let d = c.o("decision")?;
    (d.b("id") && d.s("id") == c.s("typedId") && c.at("mark").b("rest") && in_that_turn(&c, &co.socket)).then(|| d.clone())
}
