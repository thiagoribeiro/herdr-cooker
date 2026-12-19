# Decisions you hand to a coordinator

A **mandate** is what you write down to let one coordinator decide for tasks you name: say yes to a plan, say yes to a
finished delivery, or send a correction back to the agent. With a mandate, the moment such a task waits for a decision the
board puts **one structured message** in that coordinator's queue, whether its autopilot is on or not. Without a mandate
nothing changes: the decision stays with you, and the board tells you as it always did (`board.notify`).

The message is data, never a yes. It names the task, the kind of decision, the plan or commit it is about and the rights
your mandate gives; the coordinator reads the evidence (`board details`, `board summary`) and acts through the same
commands you would, with the same guards (a failed review or failed checks are never approved, `--anyway` is yours only).
This works independently of [autopilot](autopilot.md): a mandate authorizes only the named decisions and never turns
autopilot on. Nothing here changes a limit, a model or a setting, adds a task or publishes.

## Writing one

Only you write mandates: with the command, or by asking a coordinator in the chat ("let the project coordinator decide
tasks 48 to 54"), which then runs it. A task's agent or reviewer, an autopilot wake and a decision turn are refused.

```
herdr-cooker mandate add --project herdr-board --tasks herdr-board/48-54 --rights approve_plan,approve_delivery,correct
herdr-cooker mandate list                      # every mandate and where each of its decisions stands
herdr-cooker mandate revoke m1                 # take it back
herdr-cooker mandate resolve <ref> --closed    # you settled a decision whose outcome the board could not tell
herdr-cooker mandate resolve <ref> --retry     # let it be decided again
```

`--machine` or `--project <repo>` names the coordinator (none: the main Coordinator); `--tasks repo/48-54` or `repo/48` the
tasks of one repo by number. Nothing is granted by default, nothing is inferred from a repo, a summary, a report, a message
that starts with certain words or from who added a task: a task is covered only by a mandate that names it. It holds for
the herdr session it was written in. Tasks of other machines are never covered.

| right | what a decision turn may do | on |
|---|---|---|
| `approve_plan` | `board approve <id>` | a plan that waits for its yes |
| `approve_delivery` | `board approve <id>` | finished work whose review and checks passed, at the commit reviewed |
| `correct` | `board tell <id> …`, `board retry <id>` | a plan, a delivery, or a blocked task (a question its agent asks, a failure) |

A blocked task is never approved. A **blocked** decision is a question its agent asks, a review that needs something, or a
failed review, failed checks, a pull request that cannot go on or an agent the board could not start (a start, workflow
step or first message that failed, not a login, and only where an agent's terminal exists for `retry` to reach: a start refused
before one was made stays yours): the coordinator may only correct it (`tell`, `retry`),
never say yes to it, and `--anyway` stays yours. Left with you, and no decision at all: a permission prompt, a login, a failed setup, the agent's own failure, a task waiting for another that failed, a limit, work
held for you (agent control files, `.herdr-cooker.json`), a task of another machine, and a delivery whose review has not
passed.

## What happens

1. The housekeeping pass (the keeper's, so with the board closed too) finds a task that waits and is covered. Each plan
   (its hash), delivery (its reviewed commit) and blocked task (its stage, question or failure) is **one decision, entered
   once**; a new plan, commit or question is a new one and the older is `stale`. Several at once go in one message.
2. It goes in the Coordinator's own queue and is typed by the pump like your words: only when the Coordinator is at rest, and
   never in front of a message of yours (yours take it out of the queue again). A Coordinator that is not running is started.
3. In that turn (only while it lasts: the pass writes down when it ends, also after the decision was consumed or the coordinator restarted, and what you type in its terminal afterwards is yours) the coordinator may read, and **act once for each decision**. Before the command runs the board checks the
   mandate (revoked or changed: refused), the right, and that the task is still as the decision saw it, and writes a durable
   receipt. A decision with a receipt refuses every other action, a repeat included (a turn typed twice, a replay, a `batch`).

Where a decision stands (`mandate list`): `pending` (waits, with why: the Coordinator is in a turn, behind your message, off,
asks before it acts, herdr is not running), `queued`, `delivered` (typed in), `acted` (its action ran and the task has not
changed yet), `consumed` (the task moved on), `stale` (replaced, or the mandate was revoked), `deferred` (the turn ended with
no action: asked again after a minute), `failed` and `uncertain`.

## When it does not work out

- The turn ends or 15 minutes pass with no action: the decision is asked again, up to 3 turns, then `failed` and left to you.
- The Coordinator cannot start, or the shared budget has no room: it stays `pending`/`deferred` with the reason, 3 tries,
  then `failed`.
- A command that may have changed something but did not say so (a crash, a failure that is not a refusal) leaves the
  decision **`uncertain`**: the board never repeats it and opens no turn to. Look at the task, then `mandate resolve`.
- A mandates file or a coordinator's decisions that cannot be read (damaged, another version) deliver nothing, say so in
  `mandate list` and the hook log, and are never started afresh: fix or remove the file.

You are told as ever: the notification you set in `board.notify` runs for every task that needs you, mandate or not.

## What it does not promise

The board keeps its rules for what runs through its own commands. It does not shield the board's files or a coordinator's
terminal from other programs of the same user: a process that can write the data folder can write a mandate too.

## On a version already installed

A fix is only in the program that runs it. After installing this version (`herdr-cooker install` or `update`, then the
keeper and open boards restart), nothing is delegated: write the mandate you want, for instance for tasks 48 to 54 as above.
Mandates written before such a version do not exist, so no task gains rights from the update.
