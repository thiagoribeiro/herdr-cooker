// The workflows screen over the board's page: the start row (its workflow and policy picked in two lists), the runs with their steps, and
// under them what the selected line is. Every line and word is the terminal board's (webui/model/flows.rs); the buttons are the board's
// hint line for this screen (approve, fix, cancel, try again, open its session) and each asks first, as it does in the terminal. The words
// typed in the box are the intent of the workflow to start, or what a run waiting for you is sent back with.
import { h, ink } from "./dom.js";

const choose = (label, options, now, onPick) => h("select.sw-flow-pick", { "aria-label": label, onchange: (e) => onPick(Number(e.target.value)) },
  now == null ? h("option", { value: "", selected: true, disabled: true }, `${label}…`) : null, options.map((o, n) => h("option", { value: String(n), selected: n === now }, o)));
export function flowsEl(snap, { onTap, onPick, onPress, onSend, canDrive }) {
  const f = snap.flows, st = f.start, on = f.rows.find((r) => r.on);
  const box = h("textarea.sw-flow-words", { rows: 2, "aria-label": "Intent or words", placeholder: snap.send.place || "what the workflow should do, or words for a run you send back", disabled: !canDrive });
  const send = () => { const text = box.value.trim(); if (text && onSend(text)) box.value = ""; };
  const rows = f.rows.map((r, n) => {
    const cls = `sw-flow-row${r.on ? " is-on" : ""}${r.step ? " is-step" : r.run ? " is-run" : " is-start"}`;
    const el = h("li", { className: cls, role: "option", "aria-selected": String(r.on), tabIndex: 0, onclick: () => onTap(r.run, r.step), onkeydown: (e) => { if (e.key === "Enter") onTap(r.run, r.step); } }, ink(r.line));
    return n === 0 && f.empty ? [el, h("li.sw-flow-empty", ink(f.empty))] : el;
  });
  const actions = (snap.actions || []).filter((b) => b.id !== "enter");
  return h("article.sw-flows", { "aria-label": "Workflows" },
    h("div.sw-flow-start", { hidden: !!on?.run },
      choose("Workflow", st.workflows, st.workflows.length ? st.wf : null, (wf) => onPick({ wf })),
      choose("Policy", st.policies, st.pol, (pol) => onPick({ pol }))),
    h("div.sw-flow-scroll", h("ul.sw-flow-rows", { role: "listbox" }, rows), h("pre.sw-flow-detail", f.detail.flatMap((l) => [ink(l), "\n"]))),
    h("div.sw-flow-act", actions.map((b, n) => h(`button.btn${n === 0 ? ".btn-primary" : ""}.sw-act`, { type: "button", disabled: !canDrive && b.id !== "open", onclick: () => onPress(b.id) }, b.label[0].toUpperCase() + b.label.slice(1))),
      h("button.btn.sw-act", { type: "button", disabled: !canDrive, onclick: () => onPress("nextAttempt") }, "Next attempt")),
    h("div.sw-flow-send", box, h("button.btn.btn-primary.sw-act", { type: "button", disabled: !canDrive, onclick: send }, on?.run ? "Send back" : "Start")));
}
