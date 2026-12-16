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

**Authority is the human's alone, and a hash is not it.** `herdr-cooker policy authorize FILE` keeps the policy under its hash
(`<data>/policy/<hash>.json`) with a **seal**: a hash of the record and a secret (`<data>/policy/.key`, 0600) that only that command makes. Every use
reads the record again and checks the content against its name and the seal against the secret, so a file written straight into the folder, a copied
seal, an edit (a revoke undone, a date moved, another policy) is refused with its reason, before a run, a step or a launch exists under it. `policy revoke HASH`
stops anything new under it (what runs goes on); `policy list|show` read. An agent, a reviewer or an autopilot turn cannot run the writing ones
(`autopilot/allow.rs`), and **every step's agent runs with that folder and the runs' records (`<data>/exec`: each attempt's baseline and approval) read-only** (the OS mount below, for every role: a step needs a mount to start),
so it cannot write, edit or remove a record or the secret. **The same holds for every agent the board starts once a policy is authorized: manual tasks, the ordinary reviewer of a task (not only a plan's), the
compared attempts, the coordinators and the board's own headless helper calls (the watcher's)** (`plan/sandbox.rs` `fence`): they run in the same mount, with the records read-only and the key **unread**, and the data folder and every folder above it **pinned** (each is a mount of its own, so none can be renamed to put another where it was and authorize in it) (it is mounted over with an empty file), and nothing else of theirs
changes (a program in the mount that reads a policy is told its key is not readable there: only the human's own commands use policies) (their worktrees are written as before). A request names its policy by `refs.policy_hash` alone and brings no content; the hash is in the run's own, so a run keeps its policy for life. `policy authorize` is refused where no
mount can be made: without it the key could not be kept from an agent, so nothing is authorized; and where the mount is lost later, no agent starts (it says why) until it is back or `<data>/policy` is removed. The mount also keeps the shared budget ledger (what the run's cap and its unknown usage are read from) read-only (an empty file is put there when there is none yet, so it is held before the first write; the board replaces it whole from outside, the mount's own view of it may lag, and nothing in the mount reads the budget).

**What the mount is, and is not (the threat model).** It is a barrier for an agent that goes wrong by itself (a confused or over-eager program), not a proof against one that is bent on getting out. The program in it cannot edit or remove a record, read the key, rename the data folder, **connect to herdr** (`<config>/herdr`, with the sockets of every session, those there and those made later, is an empty folder in the mount, and a socket named by `HERDR_SOCKET_PATH` reads as empty), and cannot reach the execution brokers of the user's session that exist on the machine: the session bus and systemd's private sockets (`systemd-run --user`), podman's, docker's and containerd's, and the varlink ones. So it cannot ask for a pane, a service or a container, which would run outside the mount. What an agent's hook tells herdr by its socket (the session id of its conversation) is lost; the board finds the conversation by its own means (the session it started the program with, or the folder's transcripts), and it names the agent to herdr itself, from outside, once started. Checked on a scratch herdr (its own home, config and socket, the program a stand-in): outside the mount the stand-in's `herdr pane split` and `pane run` started a process; in it the same call failed and nothing was started; the board, outside, started the agent, saw it work and end, published the step's result, the gate decided `proceed`, and a manual task ran and was reviewed. **Not reached, and not claimed:** whatever else the account lets a program do from inside the mount (ssh to this machine with the user's keys or agent, `at` or cron, a program that listens on a local port and runs what it is sent), and a new kind of broker this list does not know. Nothing here is a guarantee against a hostile agent; where that is needed, run agents as another user or in a container. What the mount
does not reach, and what the person must do: an agent **already running** when the first policy is authorized was started without the mount (restart it), and the person's own shell or any program they run as themselves is the human's own account.
The human's settings are never written; what a policy asks of a row is the **lower** of it and what the human set (`limit.tokens`,
`limit.time`), and `--timeout` can lower a role's time, never raise it. `agents[n-1]` (the last repeats) is the agent of attempt n, in a setting's own form
(`claude/opus`, checked by the models catalog when authorized); none: the human's `worker.agent`, model and effort untouched.

## Tools and the fence
- `tools`: `read`, `edit`, `shell`, `web`, `mcp`, each true unless set false. The program is told with **its own arguments**, from one table
  (`Kind.tools`, `agents/tools.rs`). Claude has an **allow list** (`--tools`: the tools of the classes kept, nothing else) and `--strict-mcp-config`:
  a tool the program adds later and its subagent tool are not on the list. The opt-in `real_programs_claude_keeps_…` run proves it on the real program
  (the tools it lists at start-up, and a file made or not by the shell, the editor and a subagent asked for). Claude's arguments are proved from 2.1.348 (`Kind.tools_since`): an older version, one that cannot be read, or one that does not read as a version does not run a role that denies a class (it is refused before the claim). A class a program has no argument for
  (Codex, every other program) **blocks the role on it**: the step is not started. Refused when the policy is read, as they cannot be enforced:
  `shell` allowed with `web` denied (cutting a shell's network would cut the agent's own API), `read` denied with `shell` allowed (the shell reads every
  file), and any class denied with `mcp` allowed (an MCP server brings tools of every class).
- **Edits are the OS's** (`edit` is also checked by the fence, whatever the flag): a role that does not write runs where the unit's worktree, its git folder and the
  common git folder (refs, objects, config) are read-only, but its own attempt folder; a role that writes has only the `protected` paths read-only. Every step also has the board's records (authorizations, baselines, approvals) read-only: an agent that commits cannot rewrite the baseline that says `HEAD` moved. The mount is the plan's
  (bubblewrap, `sandbox-exec` on macOS). Where it cannot be made the step is not started; a protected path with a link along it, or a policy that cannot be read, fences the
  whole worktree. A folder outside the tree, or words in the prompt, are no barrier.

## Gates: nothing is taken on trust
- **Fingerprint** (`exec/seal.rs`): sha256 of the **bytes** of every tracked file and every untracked file git does not ignore, a symbolic link by its target (never followed),
  the exec bit, and `HEAD`. It is not `git status`: two edits of one dirty file are two fingerprints. Left out of the tree, and said: files git ignores, a submodule's own content, and the
  run's own `.herdr-cooker/step/<run>/`. A `protected` path is read from the disk itself: every file and folder under it, with its bytes and permissions, ignored by git or not,
  inside the run's own folder or not, and a link by its target.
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
that cannot be read is unknown, never zero, and blocks the run's new work until reconciled (`herdr-cooker budget`). A run whose used tokens reach the cap starts nothing more. **No hard cap, and no bound shown on the excess:** what a run is promised is its holds, which together never pass the cap; what a call uses is the program's, so each call in flight can use more than it held, all of them at once, and nothing limits by how much. The excess is counted when it is seen (once; the same total seen again is not charged again) and from then on the run starts nothing more. The tests (`policy_budget`) show it in process, with the ledger and made-up totals, not a real program. Tokens only: a subscription is never priced as an API.

## Limits
- Tools: only claude has a table entry; any role that denies a class is blocked on Codex and every other program (no proven argument). Codex's `--sandbox read-only` was not enabled (it fights the program's own access flags and was not proven).
- A step now needs the OS mount whatever its role (authorizations read-only): where none can be made no step starts.
- Linux only was run; macOS's `sandbox-exec` rules (the attempt folder, the sockets and herdr's folder refused by `network-outbound`) are written, not run. Hashing the whole tree at each gate is O(repo): no mtime cache (it could be bypassed).
- A real herdr was run only as a scratch one with a stand-in agent program (above); no real agent program was run against the fence except the opt-in `real_programs_claude_keeps_…`, and no real Dagu; the engine's own side of retries is out of reach by design (it makes no attempt).
