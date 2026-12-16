# Evolution: what each phase builds on

**For each phase of the evolution plan, the modules it reuses and the gap it fills**, as confirmed in the
[capability matrix](capability-matrix.md). A phase adds to these modules; none of them is replaced by a second
implementation. The order proposed is 1A, 1, 2, then 3, 4 and 5.

## Phase 1A: always there, hints that follow the work

- **Reuse:** `crates/board/src/board/run/ensure.rs` (one board per herdr session, under a lock; never steals the
  keyboard while you type), `crates/flow/src/keeper.rs` (the always-on tick), `crates/flow/src/board/keys.rs` (the
  one list of keys: chord, hint, menu line, web button), `crates/flow/src/board/remap.rs` (`board.keys`),
  `crates/board/src/board/view/hints.rs` and `update/menu.rs` (the `?` menu, lines already pickable).
- **Gap:** the keeper calls `ensure` when the board's process is gone during a session (with a back-off and a setting
  to turn it off), not only at herdr's start; each key gets its command line equivalent in the keys' list; the `?`
  menu takes typed words to narrow its lines.
- **Tests to extend:** `tests/board_stay*.rs`, `board_hints.rs`, `keys_list.rs`, `herdr_keys.rs`.

## Phase 1: the execution board

- **Reuse:** `view/{list,row,row_tall,row_wrap,row_fit,fields}.rs` (the rows), `crates/flow/src/state.rs` and
  `shown/states.rs` (stage → what is shown, groups), `update/{shows,pinned}.rs` (filters), `update/actions.rs`
  (what each key does to the selected task), `status_kept.rs` and `watcher/observed.rs` (the line and its age).
- **Gap:** a card layout as a projection of the same row data (no new state), filters for review and blocked, `Enter`
  or a click on a task opening its agent (today `Alt+O`), and the chat out of the way of the list by default.
- **Tests to extend:** `tests/board_rows*.rs`, `board_list*.rs`, `board_frames.rs` (frames in `tests/frames/`),
  `journey.rs` (the same card from plan to merge).

## Phase 2: live summary and the agent's own session

- **Reuse:** `agents/read_turn.rs` (turn end, tokens), `agents/activity.rs` (incremental reading per file),
  `agents/talk.rs` and `store/said_by.rs` (who said what, typed-in words already shown as yours), the journal
  (`crates/core/src/journal/`), `digest.rs` (summaries with one call at a time, back-off, evidence key),
  `delegate/brief.rs` (what a next agent is told).
- **Done:** a human turn typed in the agent's box is a journal event and a line of the brief; the reading cursor is
  kept on disk; the task panel has a timeline from the journal and a summary made while the task works, from new
  events only ([live-summary.md](live-summary.md)). The Watcher guesses no percent.
- **Tests:** `tests/journey.rs`, `typed_turns.rs`, `fallback/brief.rs`, `journal_events.rs`, `journal_timeline.rs`,
  `live_summary.rs`, `watcher_activity.rs`, `watcher_transcript.rs`.

## Phase 3: the planning workspace

- **Reuse:** `crates/flow/src/plan/` (the read-only barrier, the review of a plan, the yes), `actions/plan.rs`,
  `after/circle.rs` (circles refused), the Coordinator's chat (`crates/flow/src/coordinator/`).
- **Gap:** a plan of several tasks with versions and a diff, kept before any task is delegated; its own view.

## Phase 4: running the plan

- **Reuse:** `after/` (waits, across machines, met on merge), `shown/queue.rs` and `actions/start.rs` (slots),
  `attempts/`, `finish/` (check, review, gate), `land/`, `stall.rs`, the batch receipts with request ids
  (docs/coordinator-economy.md) for starting without repeats.
- **Gap:** dispatch of an approved plan's tasks through `--after`; pause of new starts; slots per project or
  provider beside `board.agents`.

## Phase 5: decisions and scope

- **Reuse:** `finish/waiting.rs` and the questions (`report --state blocked --kind question`), `gate.rs`,
  `agents/models/catalog.rs` (routing), `review_page/`, `crates/web/`.
- **Gap:** decisions as a list of their own on the task and the plan; a change of scope that holds only the starts it
  affects.
