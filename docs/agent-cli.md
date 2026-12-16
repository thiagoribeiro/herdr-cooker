# `agent`: a step from the command line

**`herdr-cooker agent run|status|cancel` follows one step of a run to its end, with no board and no engine, and cancels it only with proof.** The step is the one of [execution-steps.md](execution-steps.md) (a task row with a mark, in a visible agent session) on the records of [execution-contract.md](execution-contract.md). Code: `src/cli/agent.rs`, `crates/flow/src/step/{request,drive,report,cancel,census,window}.rs`.

## Commands
- `agent run --request FILE [--repo PATH] [--timeout SECONDS]` makes the run and the step once (the same request again is the same step; another request for the same names is refused), launches it once and waits for a terminal result, or for a person, or for a state that cannot be told. The request is one JSON file: `run_id`, `step_id`, `iteration` (0), `refs` and `spec` (as the contract names them) and `prompt`. It never starts a second agent or sends the prompt twice: run again, or after its wrapper died, it finds the same row and session. `--timeout` is off unless given; it counts from the attempt's record and bounds the whole attempt, also a step still `launching` (its row queued behind a slot or the budget).
- `agent status|cancel --run ID --step ID [--iteration N] [--attempt N]` (iteration 0 and the latest attempt unless named; a number that does not read is refused). `status` only reads. `cancel` asks for the cancel and settles it as below; asked again, it reads again.
- `agent decide --run ID --step ID [--iteration N] [--attempt N] [--apply] [--redo STEP]`: what may follow the step under its authorized policy, and with `--apply` the only way an attempt or a round is made (exit codes and the table: [workflow-policy.md](workflow-policy.md)). The commands a workflow's DAG runs, and the rest of `workflow …`, are in [workflow-engine.md](workflow-engine.md). `agent run` also refuses a request whose `refs.policy_hash` the human did not authorize (`herdr-cooker policy authorize`), and its `--timeout` can only lower the role's.
- stdout is one JSON object: `schema_version` 1, `run_id`, `step_id`, `iteration`, `attempt`, `status`, `outcome`, `cancel`, `session_id`, `artifacts` (names), `input_tokens`/`output_tokens` when counted, and `intervention` (`null`, or `why` and `needs`: what a person must end). Logs go to stderr. Nothing is read from a terminal.

| exit | means |
|---|---|
| 0 | completed, approved |
| 10 | completed, not approved (`changes_required`, `inconclusive`): technically done, never a success |
| 1 | failed or timed out |
| 42 | needs a person |
| 43 | its state cannot be told, or its cancel is not confirmed: nothing advances |
| 44 | cancelled, with proof |
| 45 | let go of while it works |
| 2 | no answer: the request or a flag (a `--attempt`, `--iteration` or `--timeout` that is not a number) was refused, or an error stopped it. Nothing is guessed: ask `agent status` what the step is |

## The wrapper's fate is not the step's
SIGTERM to `agent run` is an explicit cancel (with proof, as `agent cancel`). SIGINT, SIGHUP (a closed terminal; also after a SIGTERM, which stays asked), SIGKILL, a crash or the board closing write nothing: the step goes on in its pane, and the next `agent run` reattaches. Never `dagu restart`: an engine's own restart or retry is not an attempt (the attempt is the Cooker's).

## Cancel: nothing starts after it, and `cancelled` needs proof
1. **The cancel is written first**, durably. From then on `launch::may_start` refuses, inside each compare-and-set that lets a launch go further (the row is made, the row is asked for, a job claims it), so a start that commits after the cancel is refused and one that committed before is seen by it; no lock is held across an effect. A step never claimed, or claimed with no row, is `cancelled` by that: a row made in the very instant stays `todo` and is never asked for (`delegate` and the runner's claim refuse it). A session seen while the cancel is open is evidence only.
2. **The relevant work is read until it is at rest, twice, a quiet window apart**, by the task's own stop (interrupt, job ended) and `step/census.rs`: the row's job is gone by identity (`procid`, never "unknown"); every pane of the row (found by its token, never by a title; where herdr cannot say what runs in one, nothing that carries the token is ended, since the agent and its shell carry it too, and the cancel stays open) holds no agent at work and Herdr says what runs in it; nothing tied to it runs: herdr's tree below the agent, and every process of this user that carries the step's token in its environment (a child that left its terminal keeps it; Linux, `/proc`); its transcript, where one can be read, did not change. What is tied is ended (asked, then forced) only while its start still names the same process: a reused pid is never signalled. Anything running from the unit's folders or holding a file there with no tie is **named, never signalled**.
3. **Proof or nothing.** All of it clear: `cancelled`, `proof` `cancel_confirmed` with a source that says what was read. The agent may stay at rest in its pane, and be resumed by a person (the step stays cancelled). Anything else (a reading refused, a process that would not end, a stray, an agent that does not rest, a transcript still growing) leaves the cancel `unknown`: the unit and the steps after it stay blocked and `intervention.needs` names what to end. A shell that is idle proves nothing and is not used.
4. `--timeout`: the same stop and the same proof end the attempt as `timed_out` (a `launching` or `unknown` one too).

## The window between a pane and its link
A step's agent pane is a split of the unit's root pane, made with `HERDR_COOKER_STEP=<the launch's claim>` in its environment (atomic with the pane), after the row saved `paneIntent`. A row with an intent and no link finds its pane again by that token: exactly one is adopted. None, several, or one whose environment cannot be read is **not** proof that nothing was made: nothing is made again and the step is `unknown`. A title or label is never an identifier. A finished step closes its own pane (token read again, agent at rest, nothing tied to it running); every other pane stays, and a step that waits, failed, was cancelled or is unknown keeps its pane.

## Limits
- Linux reads `/proc` (the token, the open files). **macOS** cannot read the token from a process: the census always has a gap there, so a cancel is never confirmed and a pane in doubt is never taken (checked on Linux only).
- No reading of the system can exclude a writer that holds no token, no open file and no working folder in the unit right now; the proof says what was read.
- An attempt's `timeout` counts from its record's creation.
- An `unknown` step has no command to settle it by a person yet.

## Checked on real Herdr
Herdr 0.9.5, Linux x86_64, a throwaway session (`herdr --session <name> server`) with a home, config, board and stub agent of its own, never the person's session or tasks; the session was stopped after. What was seen:
- A pane made with `pane split --env HERDR_COOKER_STEP=…` has the token in `/proc/<shell_pid>/environ` (`pane process-info` gives the pid); the pane beside it has none.
- `agent run`, its wrapper killed (SIGKILL) while the agent worked, then `agent run` again: the same row and session, one prompt sent, no second pane; the result written afterwards ended it `completed`, exit 0, and the step's own pane was closed (the unit's root pane stayed).
- `agent run` then SIGTERM to the wrapper, with two children of the agent that left its terminal (one with the token, one without): the token's child was ended, the other was **named, not signalled**, and the cancel stayed `unknown` (exit 43). Once a person ended it, `agent cancel` again said `cancelled` with proof (exit 44); `agent run` after that said the same and sent no prompt.
- Not seen on real Herdr: a kill inside the window between the pane and its link (the fake Herdr's tests cover it), and `worktree open` (this does not use it).
