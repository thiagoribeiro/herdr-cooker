# The reference TDD workflow, and how it is compared with a manual session

**Test-driven work with independent tests is two catalog entries on the shared [workflow engine](workflow-engine.md), with nothing in the runtime that is about TDD.**
`docs/examples/workflows/tdd-spec/` makes the specification and the acceptance tests and proves they fail for the reason they name; a person commits what they approve;
`docs/examples/workflows/tdd-impl/` implements on that commit, with the tests and the specification read-only. Both run under a [policy](workflow-policy.md) the person authorizes.

## Why two runs
A policy's `protected` paths must exist in the worktree and are read-only to every step of the run, so the step that *writes* the tests cannot be in the run that *protects* them.
So the tests are written in run one, approved by a person, **committed by the person** (no step commits), and run two starts on that commit (`workflow start` takes the repo's `HEAD`
as the run's base commit, kept in the run's hash). Its policy says `"protected": ["acceptance"], "protected_base": true` ([workflow-policy.md](workflow-policy.md)):
the files under `acceptance/` must be exactly what the base commit holds, at every step's start, every gate and every check, and the mount keeps every step from writing them.
Putting a file back is harmless (it is the base again); an edit that stays is refused before the first step, a retry, a fix or a fallback, and again at the human's approval.

| | `tdd-spec` (run one) | `tdd-impl` (run two, on the committed base) |
|---|---|---|
| steps | `spec` (reads) → `tests` (writes `acceptance/`) → `red` (check) → human → verify | `approach` → `red` → `implement` → `build` → `lint` → `tests` → `adversarial` → `review` → human → verify |
| `red` | `acceptance/run.sh` of the tree (the tests this run just wrote) fails, **and** its output matches `acceptance/red-expect.txt` (a build error does not) | the same rule on `git archive HEAD`, the committed base: no step may move `HEAD`, so the base is RED in every round whatever the tree holds now |
| agents | the example policies give each role its own model; the engine only requires that a reader is never a writer's agent | the same, and the implementer's model is not the test writer's |

Changing the specification or the tests is a decision of a person: commit a new base, `workflow cancel` the run, start another with the new commit. What the old run proved (RED, tests,
review) is not read by the new one: a gate reads only the steps of its own run, and a run on another base commit is another run.
The budget of the pair is the sum of the two policies' `max_tokens` (2500000 and 6000000 in the examples); each run stops starting steps at its own.
The board counts input, output **and cache reads and writes** of every request, so a session of eight requests on a real repository counted about 400000 here (41000 to 124000 per request over 192 saved sessions of 8 to 30 requests): size the caps from that, not from the output alone. A step already running is never cut by a cap; only the next one is not started.

## The person's part
Authorizing a policy (`herdr-cooker policy authorize FILE`), starting a run, `decide approve|fix|push-back|reject`, committing the base and `workflow trust` are the person's commands; an agent
that drives this recipe asks and waits for each. Once run one is verified, committing `acceptance/` moves the unit's `HEAD`, so `workflow status` of that run then reads `unknown` with `approval_error: … HEAD moved`: expected, the run is over and its record (`approval-0.json`) is what was approved. `checks.json` is the project's: the example's `build`, `lint` and `tests` are Go's.

## Comparing with a manual session
The same intent, the same base commit and the same model family in each arm, in worktrees made for the trial (nothing pushed or merged):
- **A**: the two runs. **B**: one Claude Code session given the intent (`claude -p`), with the repository's own tests available to it.
- A battery of acceptance tests written by someone else, kept from both arms, run on each result with the repository's existing tests: functional quality, regressions.
- Per arm: elapsed time, interventions (each human command or message), sessions, and tokens **by model** with input, output and cache read/write from the agent's own transcripts
  (the board's ledger sums all four against a cap; the split is kept here so that cache can be read apart from the work). Coordination (the engine, wrappers, checks, a person's waiting) is reported apart from the work of the agents.
- A subscription is not an API price: the costs of both arms are reported as tokens, and an API estimate, if made, is labelled an estimate beside them. `herdr-cooker evaluate record`
  keeps a trial's assessment ([agent-evaluation.md](agent-evaluation.md)).
One trial of each arm is an anecdote; a claim about tokens needs the repetitions that page asks for.
