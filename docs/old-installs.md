# Older installs: herdr-board 1.x, herdr-superwork and herdr-board 0.2

**You do nothing.** The first run of this version takes over the older programs by itself, and says what it did in
one line (on the terminal, or on the board when it next opens). Nothing is deleted.

- `herdr-cooker doctor` looks again at any time, takes over whatever is left, and says where things stand.
- `herdr-cooker install` ends with the same lines.
- Running either again changes nothing.

"The first run" is any run: the board, a command, or the hook Herdr calls.

| Older program | What happens to it |
|---|---|
| **herdr-board 1.x** (this program's name before 2.0) | moved into `~/.herdr-cooker` and carried on: tasks, keys and history stay |
| **herdr-superwork** (an earlier working title) | moved into `~/.herdr-cooker` and carried on: tasks, keys and history stay |
| **herdr-board 0.2** (the old Rust program, now on the `legacy` branch) | set aside in `-legacy` folders, never mixed in |

## herdr-board 1.x: herdr-cooker now, carried on

herdr-board is herdr-cooker from 2.0: the same program, the plugin, the command and the home folder renamed. The board
is still the board.

**To move over:** install the plugin by its new name, then open the board as before. Everything else happens by
itself.

```sh
herdr plugin install thiagoribeiro/herdr-cooker
```

- **The home folder.** `~/.herdr-board` becomes `~/.herdr-cooker` in the same three whole steps as the one-time move of
  the home folder ([the home folder](home-folder.md)), and `~/.herdr-board` is left as a link to it, so an agent, hook
  or page that still holds an old path carries on. Remove the link once nothing started before the move still runs.
  - Only the default place moves: a home folder you named with `HERDR_COOKER_HOME` (or `HERDR_BOARD_HOME`) somewhere
    else stays where it is.
  - The old 0.2's projects in `~/.herdr-board`, if any are still there, are set aside first (below): never carried.
- **The paths inside it** (its `.json`, `.jsonl` and `.md` files in `data/` and `settings/`) that pointed into
  `~/.herdr-board` point into `~/.herdr-cooker`, and the command agents were handed becomes `…/data/bin/herdr-cooker`.
  The old launcher, `data/bin/herdr-board`, stays and runs this program, for agents that still use it.
- **The command.** `herdr-cooker`. A link `herdr-board` on your PATH to the old launcher gets a `herdr-cooker` link
  beside it; both run this program.
- **Variables.** Every `HERDR_BOARD_*` variable is read as the `HERDR_COOKER_*` of the same name when that one is not
  set, and a path in it into `~/.herdr-board` as the same path into `~/.herdr-cooker`. `doctor` names the ones still set
  by the old name: rename them in your shell's start-up file when you can.
- **Its processes.** Its keeper and page server are stopped, but only when they run the old program, and this
  version's are started.
- **Its how-to** (the `herdr-board` folder in each agent program's skills folder) is replaced by this version's
  (`herdr-cooker`).
- **Herdr's config.** Its marked blocks (`# >>> herdr-board key`, `… sidebar`) become this version's, with the same key.
  The key's action (`herdr-board.open`) is renamed to `herdr-cooker.open` only once Herdr runs the new plugin: the
  key must name a plugin Herdr has. Then the old `herdr-board` plugin is switched off (`herdr plugin disable`, not
  removed); `herdr plugin uninstall herdr-board` removes it when you like. Until you install the new plugin, the old
  one runs this version by its old id, and `doctor` says how to finish.
- **Updating from 1.x.** `herdr-board update` on 1.x fetches this version: each release carries the program under both
  names.
- **A repo's own settings file.** `.herdr-cooker.json` is read first, then `.herdr-board.json`, then
  `.herdr-superwork.json`: a repo keeps its settings with no change. Rename the file when you like. Autopilot treats a
  change to any of them as a change to the repo's settings.
- **Other machines** that still run herdr-board 1.x answer this one: it asks them by the old name when the new one is
  not found there. Update them when you can.
- **The web board.** A page still open from before answers at its old address until it is loaded again.

## What they had

Both use names this version needs:

- **herdr-superwork** kept everything in `~/.herdr-superwork/` (tasks, settings, reports, the Coordinator's chat). It
  wrote `# >>> herdr-superwork …` blocks in Herdr's config, a `herdr-superwork` how-to in each agent program's skills
  folder, and ran its own keeper and page server (with the web UI's front door).
- **herdr-board 0.2** kept its projects in `~/.herdr-board/` (herdr-board 1.x's home folder, now a link to `~/.herdr-cooker`), its settings in
  `~/.config/herdr-board/`, and a file in Herdr's state folder for the plugin. It changed Herdr's config, the agent
  programs' settings (hooks) and their skills folders.

## herdr-board 0.2: set aside, never mixed, never deleted

- **Its projects.** A `~/.herdr-board` that holds the old version's projects (folders with a `PROJECT.md`) or its own
  files (`.ticker.log`, `.machines.json`, …) is renamed to `~/.herdr-board-legacy`, whole and as it is. If this
  version's files are there too, only the old version's move into that folder.
  - Its ticker is asked to stop first, its own way (a `.ticker.stop` file), then, when the program it runs is the old one's, with a signal. While it still runs,
    nothing is moved, and the next run tries again.
  - The old version finds its projects there with `HERDR_BOARD_ROOT=~/.herdr-board-legacy`.
- **Its settings** (`~/.config/herdr-board`) move to `~/.config/herdr-board-legacy`. Herdr's state folder for it
  (`~/.local/state/herdr/plugins/herdr-board`, which this version shares by its id) moves to
  `…/herdr-board-legacy`.
- **Only what would clash is taken out**, and every other line stays as it was:
  - in Herdr's config: its key (the `herdr-board.open-popup` action), its line in the tab bar
    (`… needs-you --line`) and its sidebar rows (the `$hp_…` tokens; where it had put one row in place of Herdr's two,
    Herdr's two come back);
  - its hooks in Claude's, Codex's, Droid's, Gemini's and Copilot's settings (`… herdr-board --root … hook --agent …`),
    each file backed up first (`<file>.bak-herdr-board`);
  - its `autoproject` skill links;
  - the `herdr-board` link it put on your PATH, when that points into Herdr's plugins and not at this program.
- `HERDR_BOARD_ROOT` is read by the old version only. `doctor` says so when it is set.

## herdr-superwork: moved into ~/.herdr-cooker, carried on

- **The folder.** `~/.herdr-superwork` becomes `~/.herdr-cooker` in the same three whole steps as the one-time move of
  the home folder ([the home folder](home-folder.md)): there is never a moment without either path, and a run that is
  cut off is finished by the next.
  - `~/.herdr-superwork` is left as a link to the new folder, so an agent, hook or page that still holds an old path
    carries on. Remove it once nothing started before the move still runs.
  - A `~/.herdr-cooker` that already has this version's files is merged as that move merges: the newer of a file both
    have stays in use, the other goes to `set-aside/`.
  - The old 0.2 projects are set aside first: the two are never mixed.
- **The paths inside it.** In what the board reads back (its `.json`, `.jsonl` and `.md` files in `data/` and
  `settings/`), every path into `~/.herdr-superwork` becomes the same path into `~/.herdr-cooker`, and the command
  agents were handed (`…/data/bin/herdr-superwork`) becomes the new one (`…/data/bin/herdr-cooker`).
  - A repo's name in a task's id (`herdr-superwork/218`) is a name, not a path, and stays. Tasks, keys (`HSW-218`) and
    history carry over as they are.
  - Kept as they were: a task's artifacts, reports, the Coordinator's chat folder, the copies an older version kept
    (`data-0.2.0`), and the record of earlier moves.
  - The old launcher, `data/bin/herdr-superwork`, now runs this program, for agents that still use it.
- **The Coordinator's conversation** carries on: after its next restart it is found by its id in the moved folder, as
  after the first move.
- **Its processes.** Its keeper and page server (with the web UI's front door) are stopped, but only when the program
  they run is herdr-superwork's, and this version's are started. The front door opens on the port the old one had, so
  the web UI's shared link points at the new one with no change. A link that moved is brought along
  ([the board in the web UI (Ovis)](web-ui.md)).
- **Its plugin**, if Herdr still has `herdr-superwork` installed, is switched off (`herdr plugin disable`, not
  removed), so its hooks no longer run the old program on the moved board.
- **Its extras** become this version's:
  - its marked blocks in Herdr's config (`# >>> herdr-superwork key`, `… sidebar`) are replaced by this version's, with
    the same key;
  - a binding of a `herdr-superwork.<action>` now names this plugin's `<id>.<action>` (the same action);
  - its how-to folders are removed and this version's written;
  - Herdr's own config and state folders for the plugin are taken over into `herdr-cooker`'s.
  - Herdr's config is changed only after `herdr config check` accepts the result on a copy. It is backed up first, and
    put back if Herdr rejects it; `doctor` says so and tries again.
- **A repo's own settings file.** A repo that still has only `.herdr-superwork.json` keeps its settings: the board reads
  that file until the repo has a `.herdr-cooker.json` (or a `.herdr-board.json`).

## Only the copy the board runs from

As with the one-time move, none of this is done by a copy of the program in a git worktree (an agent working on this
code), by the tests, or by `help`, `version` and `docs`.

## Undoing it

1. Stop the board.
2. For herdr-board 0.2: rename the `-legacy` folders back.
3. For herdr-superwork: remove the link `~/.herdr-superwork`, rename `~/.herdr-cooker` back to it, and make
   `~/.herdr-cooker` a link to it (the paths written inside now name `~/.herdr-cooker`).
4. For herdr-board 1.x: remove the link `~/.herdr-board`, rename `~/.herdr-cooker` back to it, and make
   `~/.herdr-cooker` a link to it; `herdr plugin enable herdr-board` switches its plugin back on.
5. The backups of Herdr's config and of the agents' settings are beside them (`.bak-herdr-board`,
   `.bak-herdr-cooker`).
6. `herdr plugin enable herdr-superwork` switches its plugin back on.
