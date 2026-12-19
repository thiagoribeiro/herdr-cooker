<h1 align="center">🍳 Herdr Cooker</h1>

<p align="center"><b>Let your agents cook.</b><br/>Less context. Less waste. More software.</p>

<p align="center">
  <a href="docs/get-started.md"><img src="assets/buttons/install-herdr-cooker.svg" alt="Install herdr-cooker" /></a>
</p>

<p align="center"><sub>Free and MIT · runs on your machines, no hosted service · Linux and macOS · Herdr 0.9.3+ · <a href="https://thiagoribeiro.github.io/herdr-cooker/">website</a></sub></p>

<p align="center"><img src="assets/board.svg" alt="The herdr-cooker work board: tasks that need you, one ready to approve, four agents at work" width="820" /></p>

You gave three agents three jobs and went for coffee. You come back to four panes, one agent stuck on a usage limit,
one waiting on a question nobody saw, and a diff you don't remember asking for.

**Herdr Cooker is the pass in your agents' kitchen.** Every agent gets its own station: a git worktree and a branch of
its own. You choose when a second agent reviews the work and how it reaches `main`.
You run the kitchen from one board in [Herdr](https://herdr.dev), and your own checkout is never touched.

## What's on the menu

- **One board, every agent.** Claude Code, Codex, pi and a dozen more agent CLIs, side by side. You see who is
  cooking, who is stuck, and what needs you. It's one list, not twelve panes.
- **Review and merge on your terms.** By default, a second agent reviews repo tasks and you approve the merge with
  `ctrl+l`. Set `review.when never` to skip review, or `merge.by itself` to merge automatically when the
  [merge criteria](docs/gate.md#merging-by-itself) pass. A coordinator with an `approve_delivery` mandate for the
  task can approve a delivery after its review and checks pass.
- **Out of tokens? Someone else picks up the knife.** When Claude hits its limit halfway through, Codex can take over
  the same branch with the full brief: your words, the commits, the open review finding. That only happens if you set
  a fallback.
- **Plans before code, when you want them.** Ask for a plan first and work starts once it is approved.
- **Repeatable workflows, with a human at the gates.** Version 2.2.0 adds Dagu backed workflows for agent steps,
  checks and reviews. Each run keeps its policy and evidence; approval, push back and rejection stay yours. The pinned
  Dagu engine currently runs on Linux. [Workflows with Dagu](docs/workflow-engine.md).
- **Delegate named decisions.** A written mandate can let one coordinator approve plans or reviewed deliveries, or
  correct blocked tasks, within the rights you grant. A mandate is explicit and revocable; it does not turn on
  autopilot. [Delegated decisions](docs/decisions.md).
- **Your kitchen, your keys.** Everything lives on your machine. There is no service in between: the board talks to
  your local Herdr and your own agent CLIs.

## Less context, by design

Agents pay for every token they read, and they re-read a lot: rules, task lists, briefs, the same status over and
over. Herdr Cooker trims what *it* sends them, and every trim is measured against a baseline before it ships:

| What gets trimmed | Setting | Measured |
|---|---|---|
| The task list the Coordinator reads, without UI-only noise | `coordinator.contextMode minimal` | **−38%** |
| Only what changed since its last message | `coordinator.contextMode delta` | **−49%** on the next message |
| Rules by operation, the rest on demand | `worker.rulesMode profile` | **−18%** worker · **−12%** coordinator |
| A structured planner handoff instead of replaying its whole conversation | `worker.handoff compact` | up to **150k tokens** not replayed |
| No model call to read a screen the agent's own transcript already explains | `watcher.events true` | calls skipped |
| A summary reused when the evidence it was made from comes back | `summary.reuse true` | calls skipped |
| A fresh Coordinator conversation before the old one gets heavy | `coordinator.checkpoint adaptive` | at 80% of the budget |

Each one is off by default and takes one command to turn on: `herdr-cooker set worker.rulesMode profile`. None of
them adds a model call, and none changes a review, a gate or an approval. How they work:
[the Coordinator's economy](docs/coordinator-economy.md).

We measure what doesn't work, too. A code-graph MCP server looked like an easy win for exploring code. On this repo
it cost 17% *more* exploration tokens than plain `grep`, so it stayed out.

## Get cooking

You need [Herdr](https://herdr.dev) 0.9.3+, Git, and an agent CLI (Claude Code, Codex, pi or
[another one](docs/agents.md)). `gh` is optional, for pull requests.

```bash
herdr plugin install thiagoribeiro/herdr-cooker
herdr plugin action invoke open --plugin herdr-cooker
```

Type what you want and press `Enter`: the Coordinator turns it into a task. Press `ctrl+s` to put an agent on it, and
`?` to see every key.

On Linux it downloads one small program. On macOS it builds it with Cargo, which takes a few minutes. There is no Node
and no npm. `herdr-cooker doctor` checks the whole setup, and `herdr-cooker update` keeps it fresh.
[Get started](docs/get-started.md) walks you through the first run.

## A task, start to merge

```
12  Add CSV export to the reports page      claude · worker     work/12-csv-export
12  working       claude hit its usage limit after 3 commits
12  working       codex took over in the same worktree · brief: 3 commits, review finding #1 open
12  working       finished · checks running · review #2
12  ready to approve   review passed · draft PR #41              ctrl+l → you say yes
12  done          merged at the reviewed commit · branch and worktree removed
```

Codex didn't start from scratch. It got the task as you wrote it, your replies so far, the commits already on the
branch, and the review finding that was still open.

## Good to know

**What can the agents do?** By default they run with full access, so a task never waits on a prompt nobody sees.
Reviews and rules are guidance, not a sandbox. Set `worker.access ask` to have them ask first.
See [how work gets done](docs/how-work-gets-done.md).

**Will it touch my branches?** Only the ones it made: `work/<n>-<title>`, each in its own worktree. After the merge, it
cleans up its branch and worktree.

**Where does everything live?** In `~/.herdr-cooker/`: settings, tasks, closing notes, review evidence and the
Coordinator's chat. See [the home folder](docs/home-folder.md).

**More than one machine? On the phone?** One board per machine, with the other machines' tasks beside yours
([several boards](docs/several-boards.md)). In the browser, through [Ovis](https://github.com/devswha/ovis)
([web UI](docs/web-ui.md)).

**What does it cost?** The board is free. Your agent CLIs bill as usual: each task uses an agent session, plus a reviewer session when review is enabled.
That is exactly why the context trimming above exists.

**Coming from herdr-board?** Same project, new name since 2.0. An older install moves over by itself:
[older installs](docs/old-installs.md).

## Docs

[Get started](docs/get-started.md) · [The board](docs/board.md) · [Keys](docs/keys.md) · [Settings](docs/settings.md) ·
[The Coordinator](docs/coordinator.md) · [Agents](docs/agents.md) · [Models](docs/models.md) ·
[Fallback](docs/fallback.md) · [Plans](docs/plan.md) · [Limits](docs/limits.md) ·
[Automations](docs/automations.md) · [Workflows with Dagu](docs/workflow-engine.md) ·
[Workflow policies](docs/workflow-policy.md) · [Delegated decisions](docs/decisions.md) ·
[Other machines](docs/other-machines.md) ·
[Troubleshooting](docs/troubleshooting.md)

## License and thanks

[MIT](LICENSE). Copyright (c) 2026 Elias Stravik. Herdr Cooker grew out of
[herdr-projects](https://github.com/eliasstravik/shepherdr/tree/legacy-herdr-projects) by Elias Stravik. Thank you
for the original design.
