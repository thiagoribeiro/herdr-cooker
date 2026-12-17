//! The workflows screen for the web page: the lines of the list (the start row, each run, the steps of the opened one) and the detail under
//! them as the terminal board says them (board/view/flows.rs), the line the board stands on, and the choices of the start row (the
//! workflows of the catalog, the policies that fit the picked one). Nothing is worked out here: the actions are the board's own buttons.
use super::super::ink::pieces;
use crate::board::state::State;
use crate::board::update::flows::picked;
use crate::board::view::flows::{empty_note, parts};
use crate::json::*;

pub fn flows_of(s: &State) -> Value {
    let Some(f) = s.flows.as_ref() else { return Value::Null };
    let (lines, detail) = parts(s, 4000);
    let rows: Vec<Value> = lines.iter().map(|((run, step), line)| json!({ "run": run, "step": step, "on": *run == f.run && *step == f.step, "line": pieces(line) })).collect();
    let choices = s.data.flow_choices.as_array().map(|l| l.as_slice()).unwrap_or_default();
    let (w, pol) = picked(s);
    json!({
        "rows": rows, "empty": if s.data.flows.is_empty() { json!(pieces(&empty_note())) } else { Value::Null }, "detail": detail.iter().map(pieces).collect::<Vec<_>>(),
        "start": { "workflows": choices.iter().map(|c| format!("{} ({})", c.s("name"), c.s("from"))).collect::<Vec<_>>(), "wf": if choices.is_empty() { 0 } else { f.wf % choices.len() },
                   "policies": w.map(|w| w.arr("policies").iter().map(|p| p.as_str().unwrap_or("").chars().take(19).collect::<String>()).collect::<Vec<_>>()).unwrap_or_default(),
                   "pol": w.and_then(|w| pol.and_then(|p| w.arr("policies").iter().position(|x| x.as_str() == Some(p)))) },
    })
}
