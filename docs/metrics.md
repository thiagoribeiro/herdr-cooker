# Metrics: a local journal of what tasks cost

**The board writes a small journal of its own events, and `herdr-cooker metrics` turns it into numbers.** Nothing leaves
the machine, no model is called, and the journal holds no prompt, no code and no secret: only what happened, to which
task, by which role and model, and how many tokens.

```
herdr-cooker metrics                      # the last 7 days
herdr-cooker metrics --since 30d --repo herdr-cooker
herdr-cooker metrics --task HSW-12 --json
herdr-cooker metrics --delete             # delete the journal
```

## What it says

- **Tokens per task and per role** (worker, reviewer, Coordinator, Watcher, summarizer): new input, cache written,
  cache read and output. The total adds those four; `requests` is kept apart.
- **Review rounds** of each task. `--repo` takes a repo's name or its short key (`HSW`). A project Coordinator's tokens belong to its repo; the others' to no repo, so `--repo` and `--task` leave them out.
- **Lead time**, from creation to merge, split into time **working** (the agent, the check, the review, the merge),
  **waiting for you** (needs you, ready to approve, a plan to approve, stopped, failed) and **in line** (to do,
  queued, waiting for other tasks).

- **The Watcher's calls per agent-hour** (`watcher` in `--json`; the whole journal only, as its events belong to no task
  or repo): `calls` (model calls), `looks` (agents those calls covered), `skipped` (looks answered from the agents' own
  conversations instead of a call: [the Watcher](watcher.md#read-from-the-conversation-first)), `agentHours` and
  `callsPerAgentHour` / `looksPerAgentHour`. The hours are the tasks' time **working**, which also holds the board's
  own check and merge, so they are more than the agents' own and the per-hour figures a little low. With no working
  time they are `null`.

**Unknown is unknown, never zero.** A task with no tokens counted shows `-`; a task not merged, or whose creation is
before `--since`, has no lead time. The Watcher's calls are journaled with no tokens (its answer carries none), so its
row shows its number of calls and `-` for tokens, not 0. Tokens counted before the journal began are written the first time the board next reads
them, on that day, not on the days they were used.

## The journal

One JSON line per event in `journal/events.jsonl` in the data folder: `schemaVersion`, `eventId`, `occurredAt` (ms),
`eventType`, `taskId`, `repo`, `role`, `model`, and `usage` for `usage.observed`. Types: `task.created`,
`task.delegated`, `task.state_changed`, `agent.started`, `agent.turn_ended`, `check.completed`, `review.completed`,
`human.approved`, `task.merged`, `usage.observed`, `watcher.called`, `watcher.skipped`, `human.intervened` (words
typed into the agent's box: who and when, never the words), `agent.committed`, `agent.fallback`, `plan.approved`,
`decision.requested`, `agent.error`, `task.error`, and with `board.journalContext` on `context.composed` and
`context.delivered` ([below](#context-composed)). `agent.started` says `by`: `board`, or `outside` for a turn typed in
the agent's box. The live summary's tokens are the role `summarizer/live` ([live-summary.md](live-summary.md)).

- Events are read off each change to a task, under the task's own lock, so one is written once whichever process made
  the change. Tokens are the growth of the totals the board already keeps (`limit.tokens`'s), so a total read twice
  adds nothing. A conversation's tokens (its subagents' too) belong to the role it was started for, worker or
  reviewer, whoever asks for the count. The reviewer's model is not recorded.
- Every writer takes one lock and appends whole lines; a line a crash left half-written is ended first and skipped by the
  reader, which says how many lines it could not read.
- At 8 MB the file is put aside (`events-<time>.jsonl`); the 8 newest put aside are kept.
- `board.journal` turned off (`herdr-cooker set board.journal false`) writes nothing more; `metrics --delete` deletes
  every file of it.

## Context composed

`herdr-cooker set board.journalContext true` (off by default; it needs `board.journal`) measures what the board puts
together for an agent and what it hands over. It only measures: nothing is cut, no model is called. A `context.composed`
event holds `parts`, each a `category` with its `bytes`, its estimated `tokens` and a SHA-1 `hash`, never the text; a
`context.delivered` event holds the same three for the text really handed on.

- Categories: `task`, `handoff`, `plan`, `rules` (a worker's first prompt, the Coordinator's intro or news line, a hand-over's
  brief), `review` (a reviewer's brief), `snapshot`, `memory`, `budget` and `user` (the Coordinator's message and its
  context block), `rules_file` (the Coordinator's rules file, and the worker's `rules.md` for a program that takes standing rules: composed
  when written, never delivered, the agent reads it itself; such a worker's first prompt then has no `rules`), `watcher` and `digest` (their prompts). A category may come in several parts.
- The estimate is `bytes / 4`, rounded up: it errs high and is the same on every machine. It is not the provider's count.
- `metrics --json` has a `context` block (null when nothing was measured): `categories` (parts, bytes, tokens), and per
  `roles` the same per category, `composed` and `delivered` (events, bytes, tokens), `composedNotDelivered` (composed
  bytes, `rules_file` left out, above what was delivered: a floor, as the glue between parts only adds) and
  `providerInputTokens`, that role's `usage.observed` input and cache. The two kinds of tokens are never added: the
  provider's counts what the model read, the estimate what the board composed.
- A worker's first prompt is delivered where it is noted sent, typed at once or taken later from its queue. Not
  measured: words typed into an agent already running, a start that resumes a conversation.
