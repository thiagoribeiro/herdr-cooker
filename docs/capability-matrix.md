# Capability matrix

**What the board can do today, measured against the evolution plan** (planning first, a live execution view, direct
work in any agent's session). Each line was checked in the code and the tests at the time of writing (December 2026),
not taken from the plan's own analysis. **Exists** works end to end and is tested; **partial** works but leaves out
part of what the plan asks; **missing** has no code yet. Where the plan's phases take each gap up:
[evolution modules](evolution-modules.md).

The regression tests that keep today's flows working while the next phases change them are `tests/journey.rs` (a Claude
task from its plan to its merge as one card; words typed straight into an agent's box) beside the area tests the
table names.

## Plan

| Capability | Status | Where | Confirmed gap |
|---|---|---|---|
| A plan before any change, approved by you or a reviewer (`plan.approve`) | exists | `crates/flow/src/plan.rs`, `plan/{build,written,review}.rs`; tests `plan*.rs` | none for one task |
| A planner of its own (`plan.agent`) in a tab beside the worker | exists | `plan/build.rs`; `tests/plan_modes.rs` | none |
| The barrier is outside the prompt: read-only mount, worktree locked, changes put back | exists | `plan/{sandbox,lock,untouched}.rs`; `tests/plan_sandbox.rs`, `plan_untouched.rs` | none |
| A plan sent back with your words, written again | exists | `crates/flow/src/actions/plan.rs`, `store/said_by.rs::carry`; `tests/plan.rs` | old versions are overwritten: no versions, no diff between them |
| A plan of several tasks (WorkPlan, TaskSpec, versions) | missing | — | the plan is a text file per task (`plan.md`), not structured; no draft/approved/running states for a set of tasks |
| A planning conversation with no task and no worktree | missing | — | a plan always belongs to a task that was delegated; the Coordinator's chat is the only place to discuss before |
| A quick task with no plan | exists | `plan.approve none` (the default), `Ctrl+S` | none |

## Execution view

| Capability | Status | Where | Confirmed gap |
|---|---|---|---|
| Every task of every project and machine in one list, grouped by status | exists | `crates/board/src/board/view/{list,row,row_tall,row_wrap,fields}.rs`; `tests/board_list*.rs`, `board_rows*.rs` | rows, not cards: a live row has two lines (three when narrow) |
| Filters: Needs you, Working, Ready, To do, Done, Pinned | exists | `update/{shows,pinned}.rs`; docs/board.md, docs/pinned.md | no filter for "in review" or "blocked" alone |
| Stage, agent, elapsed time, line of what it does now, review tag, pull request | exists | `view/fields.rs`, `crates/flow/src/state.rs`, `status_kept.rs` | the model is in the panel only (`Alt+T`), not on the row |
| What it did (proved), what it does, next step, freshness | exists | `watcher/observed.rs` (line + "seen 12s ago"), `steps` (`report --state working`), `digest/live.rs` (while it works), `digest.rs` (after delivery); docs/live-summary.md | no percent is guessed: only one a task reported itself |
| Open the selected task's agent in one key | exists | `Alt+O` (`keys.rs` `K::Open`); docs/board.md#going-into-an-agent | `Enter` and a click do not open it (`Enter` sends or folds, a click selects) |
| Back to the board with selection and scroll kept | exists | the board key toggles back; the board keeps running in its tab | none |
| Talk to the agent from the board | exists | chat (`Space`, `view/chat*.rs`), `Ctrl+Q` next that needs you | the chat shares the screen with the list (`Alt+P` hides the side) |
| The same card through a retry or a fallback | exists | `finish/hand_over.rs`: same task id, worktree and pane; `store/handovers.rs` | none (`tests/fallback.rs`) |

## Sessions and events

| Capability | Status | Where | Confirmed gap |
|---|---|---|---|
| Turn end from the program's own hook (Claude `Stop`/`StopFailure`, Codex, pi) | exists | `agents/adapter.rs`, `crates/flow/src/hook.rs`, `turn.rs` | none |
| A turn's end, last message, error, tokens read from the saved conversation | exists | `agents/read_turn.rs` (`read_claude`, `read_codex`, `read_pi`) | only the file's last 768 KB is read |
| What the agent does now, from its conversation, read incrementally | exists | `agents/activity.rs` (cursor per file, kept on disk by the keeper), `watcher/observed.rs`; `tests/watcher_activity.rs` | none |
| Words typed straight into the agent's box shown in the task's chat | exists | `agents/talk.rs`, `store/said_by.rs` (what nobody noted is "You"); `tests/talk_who.rs`, `journey.rs` | — |
| Those words in the hand-over brief and the journal | exists | `flow/typed.rs` (read once a turn), `delegate/brief.rs`, `journal/observe.rs` (`human.intervened`); `tests/typed_turns.rs`, `fallback/brief.rs`, `journey.rs` | none |
| A journal of events (created, delegated, started, turn ended, check, review, approved, merged, usage, Watcher) | exists | `crates/core/src/journal/`, docs/metrics.md; the timeline in the task panel (`journal/timeline.rs`) | no event for a tool |
| Screen reading for programs without a readable conversation | exists | `agents/screen_text.rs`, the Watcher | the primary source for them stays the screen |
| A restart does not finish a turn twice | exists | the turn handled is kept on the task (`handled`); `hook/reconcile.rs`, `hook/lost.rs`; `tests/rearm*.rs` | none |
| Codex's events | exists (not run here) | `read_turn.rs::codex_event`; `tests/watcher_transcript.rs` | the plan's live runs with Codex were left out (Claude only) |

## Availability and hints

| Capability | Status | Where | Confirmed gap |
|---|---|---|---|
| The board opens at herdr's start, once, without taking the keyboard from typing | exists | `crates/board/src/board/run/ensure.rs`, `[[startup]]`; docs/open-at-start.md | none |
| A keeper that ticks with the board closed | exists | `crates/flow/src/keeper.rs` | none |
| The board opened again when it is closed or crashes during a session | missing | `ensure-open` runs at herdr's start only; the keeper never opens a board | the board key (`prefix+a`) brings it back by hand |
| A global key to reach it | exists | herdr's `[[keys.command]]`, offered free of herdr's own keys; `tests/herdr_keys.rs` | none |
| Hints that follow the selection and the stage | exists | `view/hints.rs` (at most four, the main first) | none |
| One list of keys: chord, name, hint, menu line, web button, docs | exists | `crates/flow/src/board/keys.rs`, `board.keys` remap | no CLI command beside each key; when a key applies lives in each `update/` arm and `hints.rs`, not in the list |
| A menu of every action | partial | `?` menu, lines pickable (`update/menu.rs`) | not searchable; `Ctrl+F` finds tasks, not actions |

## Scheduler and dependencies

| Capability | Status | Where | Confirmed gap |
|---|---|---|---|
| A task that waits for others (`--after`), across machines too, circles refused | exists | `crates/flow/src/after/`; `tests/after*.rs` | per task, not a DAG approved as a whole |
| A dependency is met only once its work is merged (done) | exists | `after/pass.rs`; docs/after.md | a research dependency counts as done with its report; nothing else is configurable |
| A dependent starts from a branch that holds its dependency | exists | a queued task starts from main at its start, after the merge | none for code dependencies |
| Slots: at most `board.agents` (4) at once, queued in order | exists | `shown/queue.rs`, `actions/start.rs`; docs/board.md | one count per machine: none per project or provider (token budgets per provider: docs/budgets.md) |
| Pause new starts, keep the running ones | missing | — | `Ctrl+X` stops one task; nothing holds the queue |
| A stall seen by rules, not a model | exists | `crates/flow/src/stall.rs` | none |

## History

| Capability | Status | Where | Confirmed gap |
|---|---|---|---|
| Done, failed and archived tasks with result, review, pull request | exists | Done filter, archive view (`Alt+A`), evidence page (`review_page/`), `digest.rs` | one record per task; decisions are not a list of their own |
| Hand-overs and attempts kept on the task | exists | `store/handovers.rs`, `attempts/` | none |
| Cost per task and role | exists | `herdr-cooker metrics`, `limits/` | per plan: missing (no plan) |

## Web

| Capability | Status | Where | Confirmed gap |
|---|---|---|---|
| The same board in the herdr web UI: list, panel, buttons from the keys' list, chat | exists | `crates/web/`, `crates/flow/src/webui/`; `tests/web_*.rs` | follows the terminal board; nothing to change before Phase 5 |
