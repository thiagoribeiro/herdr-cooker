# Workflows on the board

**The board shows every workflow run, and acts on it, through the same projection and the same guards as `herdr-cooker workflow`.** Terminal:
`alt+e`, full screen (`crates/board/src/board/view/flows.rs`, keys in `update/flows.rs`). Web: the same screen from the page's More menu
(`crates/web/src/webui/model/flows.rs`, `page/flows.js`). Nothing is stored for it: the loader reads the 12 newest runs once a second, only
while the screen is open, with `workflow::runs::read`, which projects the Cooker's records and the engine's status as `workflow status` does
([workflow-engine.md](workflow-engine.md)). A run started on the command line is the same run when the board is closed and opened again.

## What it shows
- **Start row** (always first, so an empty list can start a run): the workflow of the catalog (global, or the repo's once trusted) and a
  policy. Only workflows that are valid and policies that are authorized, not revoked and fit the workflow are offered; a policy is never
  chosen for you unless exactly one fits (`←` `→` pick the workflow, `tab` the policy). What you type is the intent; `enter` asks, then calls
  `workflow::start::start`. The job carries the policy hash and the hash of every file of the definition (its prompts too: `workflow list`'s `hash`
  covers only the DAG and the checks) as they were shown; if anything changed after the question, nothing is made. The web page has two lists and a box for the same.
- **Runs**, newest first, with the state in words: `queued running waiting_human needs_you changes_required failed succeeded cancelled
  rejected requires_intervention unknown`. Only `succeeded` is green; a doubt (engine unreachable, run unreadable, a cancel that is not
  proved) is `unknown` or `requires_intervention`, with the reason, never a success.
- **Steps** of the opened run: what they depend on, what blocks them, their attempts with role, model (`unknown` when the policy does not
  name it), duration, tokens (`unknown` when none were reported), cost (always `unknown`: the Cooker has no price list), artifacts (name and
  hash), and the session. `ctrl+n` goes to an earlier attempt.
- **Session and logs of the selected attempt**: the session is the step's own task row (`Step.session`); its logs are that row's `snap` (the
  conversation of its program, its screen where that cannot be read), loaded as for any task. `alt+o` opens the session at that point. When
  there is none the line says why (not launched yet, row gone, its claim lapsed).

## Actions
`ctrl+l` approves a run waiting for you (or tries a failed step again, on that step), `ctrl+r` fixes a round that asked for changes, words
plus `enter` send a waiting run back, `ctrl+x` cancels. Each asks first and is bound to **what was shown**: `Target {run, step, round,
attempt, seen}` (`workflow/target.rs`), where `seen` hashes the attempts, check results and the evidence of the round. The check runs inside
`decide::*` and `control::retry`, just before the one-time effect, so a change of selection, a tree edited in the session, a concurrent
`fix` or a new attempt after the question makes the old answer refused with "it changed after you were asked" and writes nothing. The
command line takes the same pin with `--round N --attempt N --seen H` (all three or none). Cancel is bound to the run id.

Opening a session changes nothing by itself; anything a person edits there changes the worktree, the evidence no longer matches `seen`, the
approval is refused and `fix` makes the next round. The gates read the worktree live.

Manual tasks are untouched: the screen is a mode of the board, closed by `esc` or the same key.

## Limits
Dagu's own log is not read; the cost is never estimated; the screen lists 12 runs.
