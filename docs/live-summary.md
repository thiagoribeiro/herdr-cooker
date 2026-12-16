# The live summary and the timeline

A task's panel (`Alt+T`, and the web board's) shows two parts above what the agent said, made while it works and
kept once it is done:

- **Summary**: a few sentences on where the task stands, made by the summary helper (`summary.agent`, Claude Haiku by
  default), with its age. When the last try failed, the summary before it stays, marked `stale:` with why.
- **Timeline**: what happened, newest last, each with its age (a turn you typed at when you typed it): the turns, who started them (the board, or you typing
  straight into the agent's box), commits, checks, reviews, hand-overs, a plan approved, a question for you, errors.
  It is read from the board's journal ([metrics.md](metrics.md)), so with `board.journal` off it says so and is empty.

## When the summary is made again

Only after something a person follows: a turn's end, a check's end, a review, a turn you typed. Tokens, a state that
flaps and the summary's own writes do not count. It is made at most once per `summary.live` (5 minutes by default) for
a task, one task at a time across the machine, and only for a task under way. `summary.live none`, or
`summary.agent none`, turns it off.

Each call is given the summary before it and only what is new since, each source read from where the last call
stopped (the steps, what the agent said, the words typed into its box, the turns handled, the reviews, the stage):
about 20 items and 12,000 characters at most, the newest kept. Nothing new and a summary there: no call, and the
summary keeps its age. A summary helper this machine refuses (`allow.agents`) starts no summary job at all.

A call that fails (the helper ends with an error, or answers what cannot be read) waits twice as long each time:
10 minutes, then 20, 40, at most an hour more than `summary.live`. A call that works starts the waits over.

Its tokens are counted apart, as `summarizer/live` in `herdr-cooker metrics`.

## Words typed into the agent's box

What you type straight into an agent's own box (not through the board) is read from its saved conversation once a
turn: at the turn's end, before a hand-over, and before an agent is started again. It is kept with the task's chat
(`said-by.jsonl`, at most 1500 characters a message), given to the next agent in its brief when a fallback or a
restart cannot take the conversation up again, and noted in the journal as `human.intervened` with who and when,
never the words.

## Where it lives

`crates/flow/src/digest/live.rs` (when and from what), `digest/attempt.rs` (the call, shared with the delivery
summary), `flow/typed.rs` (words typed in the box), `crates/core/src/journal/observe.rs` (the events),
`journal/timeline.rs` (the timeline, read incrementally), `crates/board/src/board/view/panel/timeline.rs` (the parts).
