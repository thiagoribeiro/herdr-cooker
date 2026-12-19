# Workflows run by Dagu

**A workflow is a small DAG that [Dagu 2.29.4](https://github.com/dagucloud/dagu/releases/tag/v2.29.4) runs as a separate program; the Cooker owns every step, session, attempt, result, policy and
budget, and says what a run is by reading both.** The pin and both SHA-256 values are kept in `crates/flow/src/workflow/pin.rs`; the adapter and command are in `crates/flow/src/workflow/` and `src/cli/workflow.rs`. It sits on the
[execution contract](execution-contract.md), [`agent run`](agent-cli.md) and the [policy layer](workflow-policy.md); it adds no scheduler
and no language of its own, and delivers nothing (no push, merge or deploy step exists). A TDD recipe with independent, protected tests is in [workflow-tdd.md](workflow-tdd.md). The board shows and controls runs: [workflow-board.md](workflow-board.md).

## The engine
- **Pinned**: Dagu 2.29.4, `linux_amd64` only (`workflow/pin.rs` is the one place). Release tarball sha256 `470cb19329cc6a792a1144363ce33f874ef8af224335393f13234cacd4fa8a39`, the `dagu`
  file in it `2fbeceb08618bb3585ed4908e5c404bfeeebae9d877f21efcb9d77d633cc451c`; these match the [upstream release checksums](https://github.com/dagucloud/dagu/releases/tag/v2.29.4). The program's hash and
  `dagu version` are checked before every use; a file that is not the pinned one is never run. Dagu is GPL-3.0 (the tag's `LICENSE` is the
  GPL v3 text): it is a **separate process**, never linked or shipped; the person installs it.
- **Install**: unpack the release and put `dagu` at `<data>/dagu/dagu` (or name it in `HERDR_COOKER_DAGU`). No other platform has an engine.
- **Command line only**: `enqueue`, `status --format json`, `stop`, `retry --step S --downstream`, `human-task complete|push-back`,
  `scheduler`. No API, no `dagu server`, no `dagu restart`. Its home is `<data>/workflow/engine/home` (loopback, no update check, scheduler
  `port: 0`); each call has an exact environment (`DAGU_HOME`, `PATH`, `HOME`), no provider credential. The one scheduler a human step
  needs is started on demand in its own session and found again by its process identity. It stays running between calls.
- A run id is the Cooker's; Dagu 2.29.4 refuses a second `enqueue` of an id it has (`… with ID "x" already exists`, seen on the real program).

## The catalog
A workflow is a folder: `dag.yaml`, `checks.json` (check name → argv, run with no shell) and `prompts/<role>.md`. Two places, never merged:
`<config>/workflows/<name>/` (the user's) and `<repo>/.herdr-cooker/workflows/<name>/` (a repo's, **untrusted until** `workflow trust NAME`,
which pins the exact bytes of every file; one changed byte untrusts it). Links are refused. Only a subset of Dagu's YAML is read, every key on
a list, and the file the engine gets is **rendered by the Cooker** from what was read, so the engine never sees the author's text:

- top: `name`, `steps`; step: `name`, `command`, `depends`, `action`, `id`, `with` (`prompt`, `push_back.rewind_to`). Nothing else (no `env`,
  `params`, `script`, `shell`, `retry_policy`, handlers, preconditions, child DAGs, merge keys).
- a `command` must be byte for byte what the Cooker builds: `"$COOKER_BIN" workflow step "$COOKER_RUN" NAME --role ROLE`, `… check "$COOKER_RUN" NAME`,
  `… verify "$COOKER_RUN" NAME`; no interpolation of anything else. Exactly one `human.task`, whose `rewind_to` is the first (root) agent step. Exactly one final `verify` depends on the human step and checks the approval.
- the step's `env:` is exact: `COOKER_BIN`, `COOKER_RUN`, `HOME`, `PATH`, `HERDR_SOCKET_PATH` and the board's own variables, each value of a safe alphabet.

## Run the example

[The tdd catalog entry](examples/workflows/tdd/dag.yaml) implements a greeting, checks its exact bytes, and asks for an independent review
before a person decides. It includes role prompts and the deterministic check. With Cooker and the pinned engine installed, run these commands
from this checkout. The example policy uses Claude Opus for implementation and Claude Haiku for review.

```sh
example="$PWD/docs/examples/workflows"
catalog="${HERDR_COOKER_CONFIG_DIR:-${HERDR_COOKER_HOME:-$HOME/.herdr-cooker}/settings}/workflows"
mkdir -p "$catalog"
cp -R "$example/tdd" "$catalog/"
herdr-cooker workflow validate tdd
herdr-cooker policy authorize "$example/tdd-policy.json"
```

Use the authorization hash printed above. From the Git repository you want the workflow to work on:

```sh
intent=$(mktemp)
printf '%s\n' 'Create greeting.txt containing exactly Hello, world! followed by a newline.' > "$intent"
herdr-cooker workflow start tdd --run greeting-1 --policy SHA256_HASH_PRINTED_ABOVE --intent "$intent"
herdr-cooker workflow status greeting-1
```

At `waiting_human`, inspect the worktree and the review. Use `workflow decide greeting-1 approve` to verify the approval, or `reject` to stop.
When a check or review asks for changes, `workflow decide greeting-1 fix` starts a new round with the recorded report or review.

## Commands
`list`, `validate NAME`, `trust NAME`, `start NAME --run ID --policy HASH --intent FILE [--from global|repo]`, `status RUN`, `inspect RUN`,
`cancel RUN`, `retry RUN STEP`, `decide RUN approve|push-back --feedback FILE|fix|reject`, `settle RUN EFFECT happened|not-happened`. Reads
(`list validate status inspect`) are open to an agent; every other one is the human's (autopilot refuses them). The DAG itself runs the three
wrappers; their output is one JSON and their exit code is `agent run`'s (0 approved, 10 changes required, 1 failed, 43 not known, 44 stopped).

- **`--policy HASH` is explicit.** It must be authorized and not revoked, is kept with the run, and is never taken from trust, a mandate or the
  definition. The workflow's roles must exist in it, and the reviewer and writer must name disjoint agent lists, including fallbacks.
- **`start` is a chain of one-time effects** (`effect.rs`): snapshot (bytes and hashes of the definition, prompts, checks, intent), run, unit (a
  worktree on `cooker/wf-RUN`, adopted if it is already there and clean), enqueue. Each writes its intent durably, runs with no lock held, and
  writes a receipt. A claim with no receipt is never run again on that account: a live holder is `busy`; a dead one is asked what the world says
  (the engine for the enqueue, the disk for the unit); only "nothing was made" lets a new claim run it, and anything else is **unknown**, which
  `settle` resolves once no process holds the claim.
- **Cancel** writes the run's own stop (`<run>/cancel.json`) *before* it loads or asks the engine; from then on `may_start`, `begin_step`,
  `next_attempt` and every wrapper refuse, in either order with a start. Each step is cancelled and proved by the contract; a check's
  supervisor is found by its token. A step not proved leaves the run `requires_intervention`.

## Steps, rounds and who may launch
- **Rounds are the contract's iterations** of the first step. Only `policy::decide::next_round` makes one (compare-and-set, `max_rounds`,
  tokens, a policy not revoked), by `decide fix` (a review or a check asked for changes) or `decide push-back` (a person's words, kept by hash,
  are the next round's input). The engine's retry or `human-task push-back` then runs the DAG again from the first step; the wrapper
  cross-checks the engine's iteration with the round the Cooker made, so a stale wrapper can only reach the step that is legitimately next.
- **A wrapper never makes an attempt.** Run again after being killed, `workflow step` reattaches to the session or replays the record. A new
  attempt is only `workflow retry` (the policy's `max_retries`, once per attempt). A check that was lost can be allowed one more attempt the same way.
- **The deterministic check** runs `checks.json`'s argv with no shell **inside the fence a step's agent runs in** (the code is the agent's),
  in a PID namespace that dies with its supervisor. The supervisor writes the intent first, links the process after the spawn, reads its
  output through pipes and writes the result itself, so test code never writes what a gate reads. A tree that changed is a failed check. A
  supervisor killed leaves a claim with no result: the token (`HERDR_COOKER_CHECK` in the process's environment) is looked for in `/proc`; found
  nothing → the attempt is `lost`; anything else → unknown. (Without `/proc` it is always unknown.)
- **approve** writes `approval-N.json` (every step's gate and every check's report, by hash) *before* answering the engine, and refuses if
  any of it is not what it was; the DAG's last step, `verify`, reads it all again and fails the run if the tree, an output or a report changed.

## What a run is
Never stored: `status` projects the Cooker's records and Dagu's own, and Dagu's word is never enough. States: `queued running waiting_human
needs_you changes_required failed succeeded cancelled rejected requires_intervention unknown`. `succeeded` needs the engine to say so *and*
every step approved and the human approval still verifiable; an engine that cannot be asked, or a step in doubt, is `unknown` or `requires_intervention`, never a success. An engine
that failed a step the Cooker has approved (its wrapper was cut) is `failed`, and `retry` of that step replays it.

## Transitions
| what happens | what the Cooker does | what the engine does |
|---|---|---|
| review or check not approved | the wrapper exits 10 | step failed, run `failed`; state `changes_required` |
| `decide fix` | `next_round`, then effect `retry-STEP-TAG` | `retry --step root --downstream` (same run) |
| `decide push-back` | feedback kept, `next_round` with it, effect `pushback-N` | `human-task push-back --expected-iteration` (a repeat is refused by the engine) |
| `decide approve` | gates, `approval-N.json`, effect `approve-N` | `human-task complete`, then `verify` |
| `decide reject` | run cancel, `rejected.json` | `stop` |
| a wrapper SIGKILLed | nothing yet; `retry` replays the record | step failed |
| an engine call cut | the claim stays: `unknown` until `settle` | — |

## Checked on the real engine
Dagu 2.29.4 (hash above), Linux x86_64, herdr 0.9.5 as a scratch session (`herdr --session …`, its own home, config, board and stand-in
`claude` program; the board's own folders untouched), bubblewrap. The stand-in agent writes the result and a closing note; the lab's own finisher
called `finish` from outside the fence (the agent's mount cannot reach herdr). Seen:
- the whole path on the real program, twice: tests ok → review `changes_required` → `decide fix` (same run, `implement` ran again as round 1)
  → tests → review approved → human step waiting → `approve` → `verify` → `succeeded`; and with a `push-back` instead (the round-1 prompt had
  `feedback.md`).
- `reject` (`rejected`), `cancel` while running (step cancelled with proof, run `cancelled`), a run asked to stop before it started, a
  tree changed after the review (`approve` refused), two `approve` at once (one wins, one is told it is busy), two `start` of one id at once
  (one enqueue, one wrapper), the wrapper SIGKILLed (the agent finished; one attempt and one prompt; `retry` replayed it), the scheduler
  SIGKILLed (the next command started another).
- the deterministic check ran in the real fence, and test code that tried to write the data folder, the policies, a run's effects and
  approvals failed (`real_programs_test_code_cannot_write…`).
- three bugs found only there, fixed: `human-task` takes the DAG's *name* (not its file) and no input; `reconcile` failed a step a person
  had finished meanwhile; an engine-failed step with the Cooker's step approved was `unknown` and so could not be replayed.

## Limits
- Linux x86_64 only: no macOS engine is pinned; macOS was not run. The step's agent was a stand-in, never a real `claude`/`codex` program end to end.
- The engine and the manual agents of the same user are outside the boundary (the [policy](workflow-policy.md) says what the fence holds against);
  only a step's agent and a check are fenced. The check's PID proof needs `/proc`.
- No second engine run of the same unit at once: a unit belongs to one run. A person may still edit a unit; the gates catch it.
- Not run: closing the terminal that started a detached `retry` (it runs in its own session and was seen to outlive its caller), the engine
  killed *between* its own steps, and a run on a machine that is not this one.
- A detached retry is recorded only after the pinned CLI acknowledges starting its attempt. The caller waits for that acknowledgement or
  a refusal. If the caller is interrupted while the outcome is unclear, the claim stays for reconciliation.
