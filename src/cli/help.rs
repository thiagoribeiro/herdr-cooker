//! What `herdr-cooker help` prints: every command, in a few words each.
pub const HELP: &str = r#"herdr-cooker: a work board for herdr

  herdr-cooker                     open the board here (in herdr: bind a key to the plugin action "open")
  herdr-cooker add <title> [--desc TEXT] [--repo NAME|PATH] [--delegate] [--after ID[,ID…]] [--follow-up ID] [--<setting> VALUE ...] [--research|--no-research] [--chat|--no-chat] [--on MACHINE]
                         [--route ENTRY --route.reason TEXT]
                                      (--research: research only, short for --research.only true. Its agent changes
                                       nothing in the repo; the result is its closing note. --no-research: not research only,
                                       where a default says it is. --chat: chat only, short for --chat.only true: a
                                       conversation that changes nothing and ends only when you say: finish <id>.
                                       --on: add it on another machine the board knows, as that machine adds its own.
                                       --route: the catalog's entry it works on (models catalog), with why in a line)
  herdr-cooker list [--archived] [--all] [--pinned] [--query TEXT] [--json]
  herdr-cooker status [ID ...] [--all] [--repo NAME] [--json]  current owner, next action, blockers and cached result; no model call
  herdr-cooker summary [ID ...] [--repo NAME] [--json]        cached delivery summaries and original evidence
  herdr-cooker usage [ID ...] [--repo NAME] [--json]          measured new/cache/output tokens, independently of limits
  herdr-cooker budget [status] [--json]                    shared observed use, reservations and uncertain outcomes
  herdr-cooker budget settle OWNER --used TOKENS [--ended] reconcile usage; --ended confirms a lost call has ended
  herdr-cooker agent run --request FILE [--repo PATH] [--timeout SECONDS]   run one step of a run in a visible agent and wait: one JSON on stdout,
                                      logs on stderr; asked again (or after its wrapper died) it finds the same session. Exit: 0 approved, 10 done but not
                                      approved, 1 failed or timed out, 42 needs a person, 43 not known or cancel not confirmed, 44 cancelled, 45 let go, 2 refused
  herdr-cooker agent status|cancel --run ID --step ID [--iteration N] [--attempt N]   read it, or cancel it: `cancelled` only once its work is proved ended
  herdr-cooker agent decide --run ID --step ID [--iteration N] [--attempt N] [--apply] [--redo STEP]   what may follow a step under its policy: JSON on stdout;
                                      --apply makes the attempt or round (the only way one is made). Exit: 0 proceed, 20 retry, 21 fallback, 22 fix, 42 a person, 46 stop, 2 refused
  herdr-cooker policy authorize FILE | revoke HASH | show HASH | list   the human authorizes a workflow policy by its hash (docs/workflow-policy.md); an agent cannot
  herdr-cooker evaluate cases [--json]                     initial quality, usage and friction scenarios
  herdr-cooker evaluate record ID --assessment FILE [--json]  print an assessed trial; never starts an agent
  herdr-cooker evaluate compare BASELINE CANDIDATE [--json]   compare paired records (docs/agent-evaluation.md)
  herdr-cooker batch <delegate|approve|stop|retry|review|fix|archive|restore> ID ... [--request-id ID] [--json]
                                      per-task outcomes in one call; a repeated request-id reuses its receipt without repeating work
  herdr-cooker report <id> --state idle|working|blocked|done|error [--kind question|permission|auth] [--msg TEXT] [--title TEXT]
                         [--progress 0-100] [--eta MINUTES]   (your own task, with --state working: how far, and minutes left)
  herdr-cooker describe <id> <text>          write or replace a task's description
  (a title is at most 60 characters: a longer one is shortened at a word, its full text kept in the description)
  (an <id> is repo/134; every repo has a short key, made from its name, and HSW-134 names the same task, in any
   letter case. Another key: herdr-cooker set repo.key HSW --repo NAME; the old one still names its tasks)
  herdr-cooker delegate <id> [--after ID[,ID…]|--now] [--<setting> VALUE ...] [--research|--no-research] [--chat|--no-chat] [--route ENTRY --route.reason TEXT]
                                      any work setting, for this task only: --reviewer.agent claude --merge.by itself
                                      (a refused option changes nothing on the task)
                                      --after: start only once those tasks (of any repo here, or of another machine:
                                       vm-str:ELA-3) are done, by itself;
                                      --now: start a task that waits without waiting
  herdr-cooker after <id> [ID[,ID…] | --clear]   what a task waits for: shown, changed, or dropped (it starts then)
  herdr-cooker tell <id> <text>              send a message to the task's agent
  herdr-cooker stop <id>                     stop its agent
  herdr-cooker approve <id> [--anyway]       merge finished work that waits for approval (--anyway: also when its review
                                                or its pull request's checks on GitHub failed);
                                                on a task whose plan is ready (plan.approve you): yes to the plan, the build starts.
                                                tell <id> <text> there sends the plan back with those words
  herdr-cooker pick <id> <letter>            keep one of a task's several attempts (attempts.by); the others' tabs close
  herdr-cooker review <id>                   send the reviewer's findings back to the agent
  herdr-cooker retry <id>                    send the saved error back to the agent; on a task a limit stopped: continue
  herdr-cooker fix <id>                      send failure details to the agent (never approves a merge)
  herdr-cooker finish <id>                   finish anyway, when the agent stopped without a summary or at a limit,
                                                or when the board missed it finishing (its agent at rest, the row still "Finishing");
                                                on a chat-only task: end the conversation, as it is
  herdr-cooker details <id>                  failure details, review, next steps, and what it used against its limits
  herdr-cooker rules <id> [topic]            the rare rules of a task's agent, with worker.rulesMode profile (no topic: lists them)
  herdr-cooker archive|restore|clear <id>
  herdr-cooker pin|unpin <id | machine | project> [--on MACHINE]
                                                pin a task, a machine or a project (or unpin it): it gets a yellow pin mark ★ and
                                                shows under the board's Pinned filter. --on MACHINE: a project of another machine
  herdr-cooker archive --done [--repo NAME]  archive every done task of that repo (or of every repo) in one go; one
                                                that works, waits, is to do or is pinned stays, and is counted
  herdr-cooker archive|restore --repo NAME [--on MACHINE]
                                                archive a whole project with its tasks (what works or waits is stopped
                                                first; its coordinator stops, its automations go off), or bring it back
                                                with its tasks as they were. Nothing on disk or GitHub is deleted.
                                                --on MACHINE: a project of another machine, done there
  herdr-cooker set <name> <value> [--repo NAME | --task ID | --automation NAME | --main-coordinator | --machine-coordinator | --project-coordinator REPO]
                                      change a setting: for you, for your entry for one repo, for one task, for an automation,
                                      or for one coordinator (its coordinator.* and autopilot.* settings)
  herdr-cooker unset <name> [--repo NAME | --task ID | the same coordinator flags]
                                      back to what it would be without that answer
  herdr-cooker show [<id>] [--repo NAME]     every setting and the place it came from; without an id, your own
                                      (a program setting, such as worker.agent, takes claude, codex, pi or another
                                       program herdr can start, as agy/gemini-3-pro; one that cannot do that role is
                                       refused with the reason)
  herdr-cooker models [PROGRAM]              the model names each program takes, written as a setting writes them
                                      (codex/<model>); a name it does not take is refused when it is set
  herdr-cooker models catalog [--init]       the catalog of models a task is routed to (~/.herdr-cooker/models.toml), each
                                      entry with its cost, what it is good for and how it fared; --init writes the example
  herdr-cooker models stats [--since 30d]    routed tasks by entry: tokens, cost, reviews failed, escalations
  herdr-cooker models equivalents [ENTRY]   declared same-family availability alternatives; no model is started
  herdr-cooker models catalog --init --profile corresponding   initialize proposed Claude/Codex pairs, without overwriting
  herdr-cooker metrics [--since 7d] [--repo NAME] [--task ID] [--json]
                                      what tasks cost and how long they take, from the local journal: tokens per task and
                                      role, review rounds, creation to merge (working, waiting for you); --delete deletes it
  herdr-cooker automations [add|show|change|on|off|run|firings|remove] …
                                      tasks made on a schedule or when something happens on the board; each firing adds
                                      a task and puts an agent on it. `herdr-cooker automations help` says how
  herdr-cooker coordinator                   the Coordinator (the agent behind the board's box): who it is, how it stands
  herdr-cooker coordinator tell <text> [--delegate]
                                                say something to it (it is started when it is not running); --delegate is
                                                the board's tab: what it adds from this message gets an agent at once
  herdr-cooker coordinator where             where the human was when they last wrote to it from the board (for the Coordinator itself)
  herdr-cooker coordinator context           compact task states and cached results, without a model turn
  herdr-cooker coordinator usage             total and last-request token measurements, new and cached separately
  herdr-cooker coordinator memory [JSON]     read or save decisions, constraints and questions (string arrays, at most 12 KB)
  herdr-cooker coordinator history           saved session references from checkpoints
  herdr-cooker coordinator resync            the next message carries the whole context again (coordinator.contextMode delta)
  herdr-cooker coordinator checkpoint        after saving memory, start a fresh chat with the same program, model and effort; history stays
  herdr-cooker coordinator help [TOPIC]      operating reference, one topic at a time (or all), loaded only when needed
  herdr-cooker coordinator restart           start its program again, in the same conversation
  herdr-cooker coordinator new [--agent KIND[/MODEL]] [--effort E]
                                                a fresh one; with options, that choice is for this one only
  herdr-cooker coordinator stop              close it; the next message starts it again where it left off (words still waiting go in then)
  herdr-cooker coordinator --machine …       the same for this machine's machine coordinator
  herdr-cooker coordinator --project REPO …  the same for a repo's project coordinator
  herdr-cooker autopilot                     every coordinator of this machine, with its autopilot (docs/autopilot.md)
  herdr-cooker autopilot show [--machine | --project REPO]
                                                one coordinator's autopilot as it stands now: goal, today's counts,
                                                its tasks under way, its settings
  herdr-cooker autopilot on [--machine | --project REPO] [--goal TEXT] [--autopilot.<name> VALUE …]
                                                put a coordinator on autopilot: the board wakes it to work toward its goal,
                                                within its limits; the values given are for this time only
  herdr-cooker autopilot off [--machine | --project REPO | --all]
                                                off again (--all: every coordinator of this machine)
  herdr-cooker mandate                       the decisions you handed to a coordinator, and where each stands (docs/decisions.md)
  herdr-cooker mandate add [--machine | --project REPO] --tasks REPO/48-54 --rights approve_plan,approve_delivery,correct
                                                let a coordinator decide those tasks, as far as the rights go (yours to write only)
  herdr-cooker mandate revoke ID             take it back: its decisions stop counting, the tasks are yours again
  herdr-cooker mandate resolve REF --closed | --retry
                                                settle a decision whose outcome the board could not tell
  herdr-cooker --skill                       instructions an agent can load
  herdr-cooker machines                      other machines: whether each answers, its version and free disk, or why not
                                                and what to do; and whether another machine could ask this one
  herdr-cooker sweep [--dry]                 remove what ended tasks left behind now: their temporary files, agents'
                                                files for worktrees that are gone, old build output (docs/disk-space.md);
                                                --dry: only say what would go
  herdr-cooker web-ui [link|unlink]          the board inside the web UI (Ovis): how it stands; point the web UI's shared link at it, or back
  herdr-cooker voice [end|test]              voice calls here: where the ElevenLabs key is found (ELEVENLABS_API_KEY,
                                                or ~/.herdr-cooker/settings/elevenlabs.json), the call helper on this
                                                computer, how the last call sounded, a call on now; end hangs it up;
                                                test tries this computer's sound for a call (a tone, the microphone)
  herdr-cooker version                       this program's version, and where it is
  herdr-cooker install                       write the launcher in the data folder (agents and hooks run it) for this program
  herdr-cooker doctor                        the health check: the program and its launcher, the plugin in herdr, the
                                                agent programs and their settings, other machines, disk space, leftovers
                                                to clean, older installs; each problem with what to do (exits 1 on one)
  herdr-cooker update [VERSION]              this program, in place, from the newest release (or that version)
  herdr-cooker remove-extras                 take out what the plugin added outside its own folders (the how-to
                                                files, its blocks in herdr's config); run it before unlinking
"#;
