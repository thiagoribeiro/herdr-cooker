# The Watcher

**The Watcher is the small hidden model call behind each task's "doing now" line**
([roles](roles-and-commands.md)). It looks about once a minute, only at agents that are working and whose screen
changed, and one call covers every agent. That keeps it cheap.

Change how often with `watcher.every` ([settings](settings.md)), a time with its unit, at least 5 seconds:

```
herdr-cooker set watcher.every 120s
```

Each look starts a whole program (`claude -p`, `codex exec`, `pi -p`, or another program's one-shot mode:
[agents](agents.md)), so it is built to start as few as it can.

## When it looks

- **At most about once a minute per working agent** (`watcher.every`). It used to be every 15 seconds.
- **Only at an agent that is working.** One that is idle, waits for you or has finished is not looked at.
- **Only when its screen changed.** The words on screen are compared with the last look. A spinner, a timer or a token
  count that moved is not a change, so an agent waiting on a long command costs nothing.
- **At the reviewer during a review**, and only while Herdr says the reviewer's own pane is working.
- **One call for everyone.** A call takes every agent whose minute is up, longest wait first, up to 8 per call. Nobody is
  looked at before its minute is up. To bring agents that started at different moments into the same call, a call
  holds off while another agent is more than half-way to its minute, but nobody waits more than half as long again (90
  seconds at the default). So six working agents are one program start a minute, not six.
- **One call at a time, on the whole machine**, never a second before the first comes back. The turn is a small file in
  the data folder (`watcher-call.json`), so an open board and the keeper ticking at the same moment cannot both start a
  call. A process that died holding the turn frees it within a minute. Calls start at least 15 seconds apart.
- **It gives way when the machine is busy.** The pace follows the load (the one-minute load average per core):
  - up to three quarters of the cores in use: the usual pace;
  - all cores in use: half as often;
  - from one and three quarter times what the machine can do: five times less often (one look in five minutes).
- **A failing call backs off.** Each failure in a row (no answer, a provider error) doubles the wait, up to eight times.
  The first answer brings back the usual pace.

It works the same with the board open or closed: the open board and the keeper run the same code, one at a time
([how work gets done](how-work-gets-done.md)).

## Read from the conversation first

For Claude, Codex and pi the board also reads what the agent itself writes down, its saved conversation, a little at a
time (only what was added since the last look). When that says clearly what the agent is doing, **the row's line is made from it
and no model call is made for the line**:

- **Clear:** a tool or command the agent started (`Running `cargo test``, `Editing src/main.rs`, `Reading ...`,
  `Searching for ...`, `Running a subagent: ...`, `Using <tool>`) or has just finished (`Done: ...`), written in this run.
- **Not clear:** a question or a plan waiting for you, a finished turn, an error or an interruption, a prompt that just
  went in, another program, or no conversation file. The screen Watcher looks at those as before.
- It never decides the state: that is herdr's status and the turn-end hook, as before. A question or a block cannot be
  hidden by this.
- **No percent is guessed.** An agent whose line is known costs no model call at all, and the Watcher is never asked
  for a percent or minutes left, for an agent, a reviewer or an attempt: a guess of those is not a fact. Only your own
  task (the `--progress` and `--eta` you give `report`) and the board's check (the count it reports) have a bar. The
  setting `watcher.progress` is gone; a file that still names it is read without it.
- **Its tokens are counted.** Claude answers the Watcher in its JSON envelope; each call's tokens are journaled
  (`usage.observed`, role `watcher`), and `herdr-cooker metrics` lists them under `By role` with the others.
- **The panel says where the line came from**: `Seen  in its conversation, 12s ago` (observed) or `Seen  Watcher's guess,
  40s ago` (inferred): where the line came from and how old it is. A tool that runs a long time stays the
  line, and its age shows how long ago it was written. `herdr-cooker status --json` has the same as `seen`.
- **Codex** writes its commands as small scripts (`tools.exec_command({cmd: ...})`); the command is taken out of them. A
  question it asks (`request_user_input_async`) is not a line: the screen is looked at.
- **Measured:** `watcher.skipped` in the journal counts one look per `watcher.every` for each agent whose line is read this
  way, beside `watcher.called` for the calls made. It is an upper bound on the looks saved: a screen that did not change
  would have cost no call either;
  `herdr-cooker metrics --json` gives `watcher.callsPerAgentHour` and `looksPerAgentHour` ([metrics](metrics.md)).

## Status by events (`watcher.events`)

Off by default. With it on, an agent whose saved conversation shows, from the last 10 minutes, an event that is not a
tool (a prompt that just went in, a turn that just ended while herdr still says working) is not looked at on its
screen: no model call, and its line stays what it was. Nothing is invented and no percent is made from counting tools.

- **Still looked at as before:** a question or a plan waiting for you, an error (Claude's or Codex's), a conversation whose last event is older than 10
  minutes (the clock decides, so a silent agent is never left alone for good), another program, and no conversation file.
- **The state is still herdr's** (its status and the turn-end hook): this only decides whether the screen is read.
- **Measured** by `watcher.skipped` (counted with the lines read from the conversation) against `watcher.called`.

## Between looks

The line keeps its age, counted each time the board draws, so an old line is never read as new.

Herdr's sidebar is sent the row itself ([Herdr's sidebar](sidebar.md)), so it gets the line afresh as soon as it
changes, look or no look. The Watcher itself writes nothing to Herdr.

## Before the first look

Every new run of an agent (started, told to go on, sent back after a review, a conflict or a retry) starts with no
guess. The first look takes about a minute. Meanwhile the task's line is never a bare "…":

- **It had a sentence before:** that sentence stays, with its age in front (`12m ago: Running the check`), so it is not
  read as new.
- **Its first run:** `Just started`, or `Review just started` for a reviewer (a new agent every round). After three
  minutes with still no sentence (the Watcher's calls fail), it says `No status yet`.
- **With the Watcher off,** no sentence comes and the line stays empty.

The Watcher's prompt shows it a few example sentences (`Fixing the two failing tests`,
`Waiting for the PR review on GitHub`), and so do the agents' instructions for reporting. What they write is shown
exactly as written. The list, the task panel, the whole-task page and Herdr's sidebar all say the same words.

## A lighter start

With Claude as the Watcher (the default):

- It starts with nothing of yours loaded: no MCP servers, plugins, hooks, skills or `CLAUDE.md`
  (`--safe-mode --strict-mcp-config --disable-slash-commands`), and a two-line instruction instead of Claude Code's own
  long one. Logging in works as always.
- A Claude too old to know these options is started the plain way from then on.
- The prompt is smaller: the last 30 screen lines (3000 characters) instead of 40 (5000), and 800 characters of the
  task's description instead of 1500.

Codex and pi start as before: pi's options for loading less saved nothing when measured.

## Measured

On the 8-core machine this was built on (Claude Code 2.1.296, `claude-haiku-5-5`, load average about 9.5 while
measuring), processor time of the program itself:

| | One call | Six working agents, a minute |
|---|---|---|
| Before: every 15 seconds, a call per agent, up to 4 at once | 1.55 s of processor time, 5.1 s in all | 24 calls: about 37 s of processor time |
| Now: once a minute, one call for all, lighter start | 0.9 s, 2.6 s in all (six agents in one call: 1.1 s, 4.6 s) | 1 call: about 1.1 s of processor time |
| Now, on a machine at twice its capacity | the same | a call every five minutes: about 0.2 s a minute |

That is about a thirtieth of the processor time, and never more than one Watcher program running. For comparison, the
other programs' plain one-shot calls: `codex exec` 1.4 s of processor time, `pi -p` 2.0 s.
