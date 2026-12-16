# Steps run by an agent

Following, cancelling and reattaching to a step from the command line: [agent-cli.md](agent-cli.md).

**A step of the [execution contract](execution-contract.md) is run by a visible agent, as a task row of its own, and ends
with a result, never with a delivery.** Code in `crates/flow/src/step/`. It starts no engine and decides nothing about what
follows a step ([workflow-policy.md](workflow-policy.md) does); it makes the one launch safe and the one end honest.

## Launch
- **The unit is prepared before.** `step::start::start(repo, ref, prompt)` refuses, before any claim, unless the unit's
  worktree is a worktree of the repo (not its own checkout) on the declared branch. Nothing is made, renamed or cleaned: every
  step of the unit gets the same declared worktree and branch, each in a pane of its own in the unit's space, made with the launch's token ([agent-cli.md](agent-cli.md)); the unit's root pane stays the unit's, and a finished step closes only its own. The repo's `.git/info/exclude` gets the rule for `.herdr-cooker/` when a step starts, so the step's result and outputs are never part of a commit of the unit.
- **Claim, then row, then queue.** The contract's claim (`planned` → `launching`) is taken first; the row is made with its
  mark `step {run, step, iteration, attempt, claim}` in the one write that creates it (`create_with`), then asked for like any
  task (slots, `board.agents`, shared-budget admission before the program and before every prompt). Its own settings: no
  clean-up, no plan, not research, not chat.
- **A row is not an agent.** The step is `launching` until Herdr shows the agent in the row's own pane (`Live`), and then
  `running` with the task id as its session. A row queued, refused by the budget or waiting for a slot proves nothing.

## Recovery (`step::settle::reconcile`)
Found by the mark, never by what the row holds. No row: `unknown` (nothing is made again). A row never queued is queued once
(only while `todo`, atomically); one asked for already is left to its own job. Evidence is Herdr's, asked: the authenticated
pane list and agent list.
| Herdr says | Evidence |
|---|---|
| an agent in the row's pane, and its name | `Live` |
| the pane in the list with a terminal of the row, no agent, and only its shell running (`pane_idle`), the row not starting | `SessionGone` (`NeverStarted` before the first start) |
| the pane and every terminal of the row gone from the list, no agent of its name, the row seen in a terminal | `SessionGone` |
| anything else: another terminal in the pane, a pane moved, something still running, no answer, no pane id | nothing: `unknown`, the unit stays held |

An agent that is not there is **not** a proof. A row that failed before any pane was made (no program could have run) is the one
`NeverStarted` from the row's own record. Limit: an agent that exited to its shell while a helper still writes is told by
`pane_idle`; a transcript still growing is not read.

## The row and the record follow each other (`step::settle`)
Run after every job of the row and every hook reading, one table: the row waits for a person (`asks`, `nosummary`, `failed`,
`stopped`) → the step is `needs_human`; the row works again (a reply, a typed turn) → `resume`. A failure before the finish
never leaves a step `running`. A step ends here in one way only: a person marks its row done (`report <id> --state done`) and its own result is there, which finishes it as `end` does; with no valid result the row is put back to waiting ("Marked done, but …") and the step is `needs_human`. Saying done is no result.

## No automatic retry
A step is never started again on its own: no hand-over to another agent (`worker.fallback`), no model change (`model_refused`),
no "carry on" after a passing provider error and no waiting for an allowance. Each falls to the normal failure, so the row
fails and the step waits for a person. A new attempt, another model or a retry is the policy's ([workflow-policy.md](workflow-policy.md)), with a proof first.

## The end (`step::end`, from `pipeline`)
Every road to delivery goes through `pipeline`; for a step it ends in `step::end`. Commit, sync, check, push, pull request,
review and merge never run, and the unit's worktree is not tidied. The agent writes, under its worktree,
`.herdr-cooker/step/<run>/<step>/<iteration>-<attempt>/result.json` and its declared outputs:
`{"schema_version":1,"run_id","step_id","iteration","attempt","identity_hash","outcome"}` (`approved`, `changes_required` or
`inconclusive`), exactly those fields, each equal to the step's own. Another attempt's file, a missing, malformed or cut one, an
unknown outcome or a missing output is **no result**: the step is `needs_human` (barrier closed). Only declared outputs are
published (`exec::manifest::publish`, from the open file); then `finish(completed, outcome)` verifies them. `completed` with
`changes_required` is a finished step that asks for another round: never approval. A repeat hook, a late turn end or a second
`finish` finds the step over and changes nothing.

Usage is the row's cumulative count (every conversation of it, subagents and cache included): `input_tokens` is input plus cache
written and read, `output_tokens` the output; none when the count is not complete.
