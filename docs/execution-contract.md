# The execution contract

**A run, its steps and their attempts are records on disk, with what happened kept apart from what it concluded.** This is
the state a workflow engine, the headless executor and the board read. It starts no agent and schedules nothing: code in
`crates/core/src/exec/` only keeps the records and the rules that make a repeat safe. (Not the task *attempts* of
[attempts.md](attempts.md), which are several tries at one task.)

## Identity
- `run_id` / `step_id` / `iteration` (a push-back round) name a step. `attempt` (1, 2, …) is given by the Cooker: an engine's
  own run id or restart is never an identity, and its retry is never an attempt. Names are 1 to 64 of `A-Za-z0-9._-`, not
  starting with a dot.
- On disk: `<data>/exec/<run>/run.json` and `<run>/<step>/<iteration>-<attempt>/step.json`, with `artifacts/` beside it. One file
  per execution, written durably ([state-files.md](state-files.md)): one write is one commit. All changes are under the run's
  lock `exec:<run>`, held to read-change-write and never across an effect.
- `schema_version` is 1. A record of another version, with an unknown field, or cut short is an error that changes nothing
  (a corrupt file keeps a `.corrupt-…` copy); it is never taken for "no record", so nothing is made twice.
- **Hashed (`sha256:<hex>`, canonical JSON, keys sorted):** the run's `run_hash` = run id, workflow (name, hash), prompts
  (name, hash, in name order), policy hash, base commit; a step's `identity_hash` = `run_hash`, step id, iteration and its
  spec: role, unit (id, branch, worktree), `writes`, params, inputs (name, hash, size) and declared output names.
  **Not hashed (it changes):** attempt, `rev`, status, outcome, cancel, claim, session, late sessions, proofs, usage, published
  outputs, times.
- Asking again for the same key with the same hash gives back the record as it is, in any state, and writes nothing. The same
  key with another hash is refused. Steps of one unit name the same branch and worktree, and two units of a run never name the same branch or worktree (a worktree is written by one unit's steps, one after the other).

## Status, outcome, cancel
| | values |
|---|---|
| status (what the work is doing) | `planned`, `launching`, `running`, `needs_human`, `unknown`; terminal: `completed`, `failed`, `cancelled`, `timed_out` |
| outcome (what it concluded) | `approved`, `changes_required`, `inconclusive`; only with `completed`, and `completed` always has one |
| cancel | `none`, `requested`, `confirmed`, `unknown` |

Moves: `planned` → `launching` (the claim), `failed`, `cancelled`; `launching` → `running` (the link), `unknown`, `failed`;
`running` → any of `completed`, `failed`, `timed_out`, `needs_human`, `unknown`, `cancelled`; `needs_human` → `running` (`resume`, when a person answered) or an end;
`unknown` → `running`, `completed`, `failed`, `cancelled`. A terminal status moves no more. An attempt folder with no `step.json` (a write that failed) is not an attempt: asking again never rewrites the attempt before it. Technically done is not approved:
`completed` + `changes_required` is a finished execution that asks for another round.

**Terminal is not safe.** An attempt that is `failed` or `timed_out` may still have a live agent. What frees its unit (a
writing step of the same unit may start) and allows `next_attempt` is a **proof** that its work stopped (`Step::free`: a proof,
and no cancel `requested` or `unknown`): `result` (only on `completed`), `cancel_confirmed`, `session_gone`, `never_started`
(an executor's evidence, with its source) or `operator` (a human, by name, for an `unknown` attempt only: the contract cannot
check it). `abandon` ends an `unknown` attempt as `failed` with no proof: its unit stays held. `add_proof` adds one later.

`barrier(step)` is the basic gate before anything that follows an attempt: open only for `completed` + `approved`, a result proof,
no cancel and every declared output verified. It is necessary and never enough: whether a successor runs, a push-back round
starts or a person is asked is decided by the policy layer ([workflow-policy.md](workflow-policy.md)), reading status, outcome and barrier. A run can also be asked to stop as a whole (`exec::cancel::request_run_cancel`, durable and read by `may_start`, `begin_step` and `next_attempt`): nothing of it starts after, also a step with no record yet ([workflow-engine.md](workflow-engine.md)). This contract and the
executor never turn `changes_required` or `needs_human` into a decision and never retry on them; only `failed`/`timed_out`
with a proof may be tried again.

## Launching without launching twice (for the executor, BRD-49)
How a step is run by an agent on top of this: [execution-steps.md](execution-steps.md).

`launch(step, effect)`: (1) `claim_launch`: `planned` → `launching` with a claim of its own, durable, lock let go (refused while a
cancel is open, or while another writing step of the unit is not free); (2) `effect()` runs with no lock held, at most once per
claim; a second `launch`, at the same time or after a crash, gets `Already` and does not run its effect; (3) `link` under the
lock: the session is the step's only if the claim is still the current one and no cancel was asked, otherwise it is kept in
`late` and nothing else changes (a cancelled or reconciled step is not brought back, and the session is still there to stop).
An effect says `NotStarted` (the attempt ends with that proof) or `Unknown` (the attempt is `unknown`).

## Reconciling (for recovery and cancel, BRD-50)
`reconcile(step, evidence)` on `launching`, `running` or `unknown`: `Live(session)` reattaches (another session than the one
linked is only evidence); `Ended(proof)` ends it `failed`; `Nothing` makes it `unknown`: no PID and no missing result lets a step
be launched again. `resolve_unknown` is the same for an `unknown` attempt. `request_cancel` → `confirm_cancel(proof)` (the
attempt is `cancelled`) or `cancel_unknown`; while a cancel is open the attempt blocks its unit and its successors. This
contract has no real Herdr evidence: the executor supplies it ([agent-cli.md](agent-cli.md)). A `launching` step is cancelled too (`launching` → `cancelled` or `timed_out`, with its proof; so is `unknown` → `timed_out`), and a session seen while a cancel is open is evidence only: it never brings the step back. `may_start(ref, claim)` is the one check, made inside each compare-and-set that lets a launch go further (the row is made, the row is asked for, a job claims it): it says no once the claim is not the row's, a cancel is open or the step is over.

## Artifacts
`publish(step, name, root, rel)` is in two phases. (1) The file: `rel` is opened name by name under `root` without following a
link (`safe_open`), checked to be a plain file, and copied once from that open file, hashed on the way, synced, renamed to
`artifacts/<hash>`, its folder synced. (2) The reference: an entry `{name, sha, size}` in the step's record. Only an entry is an
output: a file with none (a crash between the phases, a failed record write) is kept and counts for nothing; an error says
the output was not published, not that nothing was written. A name with an entry is never given other content; the same
content again is the entry already there. Only outputs the spec declares are published, while the step runs. `finish(completed)`
needs each declared output published and `verify`d (read again and compared to its hash). A folder outside the worktree is a
place, not isolation: the hashes are what a gate relies on.
