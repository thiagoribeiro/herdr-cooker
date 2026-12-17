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
| `protected_base` | with `protected`: those paths must be exactly what the run's base commit holds (bytes as `git add` would see them, so the repo's eol rules apply; exec bit, no extra or missing file, ignored or not), at every step's start, gate and workflow check; the run's base commit is the one thing no step can move |
| `max_retries`, `max_rounds`, `max_tokens` | attempts after the first, push-back rounds, tokens of the whole run |

**Authority is the human's, and what that holds against is stated here, not promised.** `herdr-cooker policy authorize FILE` keeps the policy under its hash
(`<data>/policy/<hash>.json`) with a **seal**: a hash of the record and a secret (`<data>/policy/.key`, 0600) that only that command makes. Every use
reads the record again and checks the content against its name and the seal against the secret, so a file written straight into the folder, a copied
seal, an edit (a revoke undone, a date moved, another policy) is refused with its reason, before a run, a step or a launch exists under it. `policy revoke HASH`
stops anything new under it (what runs goes on); `policy list|show` read. An agent, a reviewer or an autopilot turn cannot run the writing ones
(`autopilot/allow.rs`: a refusal of the command, not a barrier).

**Two kinds of agent, and only one is fenced.** *A step's agent* (a task the workflow made) runs in an OS mount (bubblewrap; `sandbox-exec` on macOS) for every role, with
`<data>/policy`, the runs' records (`<data>/exec`: each attempt's baseline and approval) and the budget ledger read-only, the key reading as empty, and the data folder pinned against
a rename. A policy is refused where no mount can be made, and a step is not started where it is lost. *Every other agent* (a task by hand, its reviewer, compared attempts, the coordinators,
the board's own helper calls) **is in no mount and runs exactly as it did before a policy existed**: it keeps the user's login, keyring (`gh`), session and container services, `sudo` and the herdr CLI, and
a machine with no mount keeps them all. It is the user's own account, so such an agent **can read the key and the records, and so can forge an authorization or a gate record**: the seal
protects against a step's agent, against a file put there by mistake and against an edit by hand; it is not an anchor against a program running as the user without a mount. A real anchor needs
something an agent of the same account cannot reach (another OS user that owns the verifier and the key, or a signature made with a secret only the person types, checked by code the agent cannot replace): neither is part of this change. **This scope is the accepted one** (decided for the human, by their delegate, with the alternatives in front of them): agents of the same user that run unrestricted are outside the protection and can, technically, forge an authorization or a record; nothing here promises authority that cannot be violated against them, and a separated identity or protected verifier is not planned in this work.

**The step's mount: what it is, and is not (the threat model).** It is a barrier for a step's agent that goes wrong by itself (a confused or over-eager program), not a proof against one bent on getting out. The program in it cannot edit or remove a record or the ledger (the folder that holds it is guarded whole, so a ledger the board writes later is covered too), cannot read the key or rename the data folder, **cannot connect to herdr** (`<config>/herdr`, with the sockets of every session, those there and those made later, is an empty folder in the mount, and a socket named by `HERDR_SOCKET_PATH` reads as empty), and cannot reach the execution brokers of the user's session that exist on the machine: the session bus and systemd's private sockets (`systemd-run --user`), podman's, docker's and containerd's, and the varlink ones. So it cannot ask for a pane, a service or a container, which would run outside the mount. **Nor can it use the board's own files to have one started:** the board's whole home (`<data>`, the settings and the reports) is read-only in the mount, and what is written there later by the board is read-only too. Open to it are only its own row's folder (its state and closing note), its own reports, the locks every command takes (`<data>/locks`) and `<data>/asked-jobs/step`, the one queue folder the keeper reads for a step's own row (a job asked there for any other task is dropped; a row's finish gets to the keeper from the step's hook). So `add`, `delegate`, a task's file, a scheduled automation, a setting or a mandate it writes fail with a read-only error, and no task or schedule of its making exists for the keeper to start with no mount. Its own row's folder is open to it (its state, its closing note), so it can edit the row's file, and that changes nothing the board decides from: which attempt the row is, and what its policy asked of it (its agent, its limits: the row's own settings count for nothing), are kept by the board in `<data>/exec/@rows/` (read-only to it) and read before the row's own; the worktree its fence guards and its end is checked and sealed against are the step record's. A task's id is the folder it is in, not what its file says, and a repo, a route, a `repoFile` or a `carried` block written in a step's row is not read. So a row whose mark was taken off, whose id was rewritten, whose stage was set to `queued`, whose limit was raised or whose worktree was changed is still the step's row, with the step's limits and worktree, and is only ever started in the mount. **Not reached, and not claimed:** whatever else the account lets a program do from inside the mount (ssh to this machine with the user's keys or agent, `at` or cron, a program that listens on a local port and runs what it is sent) and a kind of broker this list does not know. A file the board acts on that is **outside** its home (a repo's own files in the worktree the step writes, the user's own agent settings under `~`) is not guarded by this: the mount guards the board's home, and the worktree is the step's to write by design. The board's own headless helper calls (summaries and the like) read what a step wrote, run unmounted, and are started with no tools (`claude --tools ""`; for the other programs the program's own default). Nothing here is a guarantee against a hostile agent; where that is needed, run agents as another user or in a container. A step's agent already running when the first policy is authorized was started without the mount.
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
- A step needs the OS mount whatever its role: where none can be made no step starts. A manual task needs none.
- Linux only was run; macOS's `sandbox-exec` rules (the attempt folder, the sockets and herdr's folder refused by `network-outbound`) are written, not run. Hashing the whole tree at each gate is O(repo): no mtime cache (it could be bypassed).
- A real herdr was run only as a scratch one with a stand-in agent program (above); no real agent program was run against the fence except the opt-in `real_programs_claude_keeps_…`, and, when this page was written, no real Dagu (it is run in [workflow-engine.md](workflow-engine.md), which also fences the deterministic checks of a workflow with `policy::fence::check`); the engine's own side of retries is out of reach by design (it makes no attempt).
