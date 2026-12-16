# Policies, gates and budget of workflow steps

**What a step may do, what must hold before what follows it starts, and what a run may spend: decided by a policy the human
authorized, read again at every gate.** Code in `crates/core/src/exec/{policy,seal}.rs` and `crates/flow/src/policy/`. It sits on the
[execution contract](execution-contract.md) and [steps](execution-steps.md); it starts no engine, schedules nothing, and a task nobody put in a
workflow never reaches it.

## The policy, and who authorizes it
A policy is one JSON file, hashed (`sha256:…`, canonical). `schema_version` 1, and no field outside this list (a `push`, `merge` or `deploy` is refused):

| field | means |
|---|---|
| `roles.<name>` | `writes`; `inputs`, `outputs` (names); `tools`; `timeout_ms`; `max_tokens` (one attempt); `agents` |
| `protected` | paths of the unit's worktree no step may change (acceptance criteria and their tests); each must exist, inside the tree |
| `max_retries`, `max_rounds`, `max_tokens` | attempts after the first, push-back rounds, tokens of the whole run |

**Authority is the human's alone.** `herdr-cooker policy authorize FILE` keeps the policy under its hash (`<data>/policy/<hash>.json`, read again
and re-hashed on every use); `policy revoke HASH` stops anything new under it (what runs goes on); `policy list|show` read. An agent, a reviewer or an
autopilot turn cannot run the writing ones (`autopilot/allow.rs`). A request names its policy by `refs.policy_hash` alone and brings no content:
a hash nobody authorized is refused, and any change (a model, a limit, a retry, a fallback) is another hash. The hash is in the run's own, so a run keeps
its policy for life. The human's settings are never written; what a policy asks of a row is the **lower** of it and what the human set (`limit.tokens`,
`limit.time`), and `--timeout` can lower a role's time, never raise it. `agents[n-1]` (the last repeats) is the agent of attempt n, in a setting's own form
(`claude/opus`, checked by the models catalog when authorized); none: the human's `worker.agent`, model and effort untouched.

## Tools and the fence
- `tools`: `read`, `edit`, `shell`, `web`, `mcp`, each true unless set false. The program is told to deny a class with **its own flag**, from one table
  (`Kind.tools`, `agents/tools.rs`): claude `--disallowedTools` and `--strict-mcp-config` (the opt-in `real_programs_claude_denies_…` run proves each class on the
  real program: the tools it lists at start-up and what it does when asked). A class a program has no flag for (Codex, every other program) **blocks the role on it**:
  the step is not started. Two combinations are refused when the policy is read, as they cannot be enforced: `shell` allowed with `web` denied (cutting a shell's network would cut the agent's own API) and `read` denied with `shell` allowed (the shell reads every file).
- **Edits are the OS's** (`edit` is also checked by the fence, whatever the flag): a role that does not write runs where the unit's worktree, its git folder and the
  common git folder (refs, objects, config) are read-only, but its own attempt folder; a role that writes has only the `protected` paths read-only. The mount is the plan's
  (bubblewrap, `sandbox-exec` on macOS). Where it cannot be made the step is not started; a protected path with a link along it, or a policy that cannot be read, fences the
  whole worktree. A folder outside the tree, or words in the prompt, are no barrier.

## Gates: nothing is taken on trust
- **Fingerprint** (`exec/seal.rs`): sha256 of the **bytes** of every tracked file and every untracked file git does not ignore, a symbolic link by its target (never followed),
  the exec bit, and `HEAD`. It is not `git status`: two edits of one dirty file are two fingerprints. Left out, and said: files git ignores, a submodule's own content, and the
  run's own `.herdr-cooker/step/<run>/`.
- **Baseline** (`baseline.json`, taken before the claim, the first one kept). At the end of an attempt the unit is as its role allows or the step is held (`needs_human`):
  a role that does not write changed nothing; one that writes changed no protected file and moved no `HEAD`.
- **Seal** (`approval.json`): an approved step writes the fingerprint after it, its inputs and its outputs. `gate::check` reads it all again: its barrier, its record, each input's
  producer (itself open), its outputs' hashes, and the unit (tree, `HEAD`, protected files) against the last approval of the unit. A producer that asked for changes only feeds a round (its outputs verified). An input no step published and no
  role makes is external: held by its hash alone.
- **A step starts only when** its inputs' producers are open and the unit is as the last approval of the unit left it: a second edit with the same status, a link put where a file
  was, a manual commit or a replaced output closes it, with the reason, and nothing is claimed. A failed writing attempt that left the unit changed blocks its own retry until it is put back.

## What follows an attempt (`agent decide`)
`herdr-cooker agent decide --run R --step S [--iteration N] [--attempt N] [--apply] [--redo STEP]` prints one JSON object (`decision`, `why`, `applied`, `next`, `run_tokens`: the run's observed tokens, `null` while one is unknown); exit 0 proceed, 20 retry,
21 fallback, 22 fix, 42 a person, 46 stop, 2 refused. **Only `--apply` makes an attempt or a round**, and the same call again finds it: an engine's own retry (a Dagu retry, `restart`) is no
attempt and cannot pass a limit.

| the attempt | decision |
|---|---|
| completed, approved, gate open | `proceed`; a closed gate: a person |
| completed, `changes_required` | `fix` (a new iteration of `--redo STEP`, this one's outputs as inputs) while `iteration < max_rounds`, else `stop` |
| completed, `inconclusive`; `needs_human`, `unknown`, running | a person |
| failed or timed out, proof `never_started` or `session_gone`, unit untouched, attempts ≤ `max_retries` | `retry`; on the next `agents` entry only when the program refused its model: `fallback` |
| no proof, a cancel, an operator's proof, a changed unit | a person; `cancelled`: `stop` |

A retry, fix or fallback also needs the run to have tokens (below). A fallback is never a way round a block: it needs the program's own model refusal.

## Tokens of a run
The shared ledger is the one place. A step's row is its own owner (`task:<id>`); in the write that reserves, the owner is **tied** to run, step and attempt, and the run's `max_tokens` is a third
ceiling beside `budget.tokens` and `budget.projectTokens`, computed from the run's owners' own observed totals and holds, under the ledger's lock. So: two launches never get the same last balance (the second
waits, queued); asking again reserves nothing twice (same row, same owner); nothing is counted twice (a total is the owner's, observed once; `Step.usage` is for display); a run works with no human budget set. A usage
that cannot be read is unknown, never zero, and blocks the run's new work until reconciled (`herdr-cooker budget`). A run whose used tokens reach the cap starts nothing more. **No hard cap:** a call in flight
can pass it by up to one `budget.reserve`. Tokens only: a subscription is never priced as an API.

## Limits
- Tools: only claude has a table entry; Codex's `--sandbox read-only` was not enabled (it fights the program's own access flags and was not proven).
- Linux only was run; macOS's `sandbox-exec` rule for the attempt folder is written, not run. Hashing the whole tree at each gate is O(repo): no mtime cache (it could be bypassed).
- No real Herdr and no real Dagu were run for this; the engine's own side of retries is out of reach by design (it makes no attempt).
