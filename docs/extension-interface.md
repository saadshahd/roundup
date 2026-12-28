# Extension interface

An Extension is one module exporting `register(on, hello, $)`, named by one path in its manifest. The host runs action Hooks, and draws a panel for an Extension granted `panel`.

## Manifest

`rup-extension.json` = `{ name, module, permissions, uses?, types?, commands? }`. Permissions are declared and enforced by `rupd`. `uses` lists the capabilities the Extension needs, read before it starts: `panel`, `service`, `agents.place`, `agents.settings`, `asks`, `todos.own`, `decide`, `history` (`$.history.read {since?, before?, limit, todo?}`: the Project's past asks from Claude Code, newest first, at most 200 a call, each with its marks and a title of at most 80 characters, and the count of sessions by engine; no message text leaves the Daemon; HU200), `github` (`$.github.prCreate`, `.branchRules` and `.prAutoMerge`, through the owner's `gh`; HU26; `prCreate` opens with the installation token of the App the `prAppClientId` and `prAppKeySecret` text settings name, each the name of an environment variable of the Daemon, and sets the `labels` the repository has, naming the rest in `missingLabels`; HU97, HU98), `ci` (`$.ci.start {todo, step, branch, answer?}` and `$.ci.stop {todo}`: start, answer and cancel a Todo's CI run through the owner's `gh`; HU13). `service` is granted on declaration; the others only by the owner's approval, which pins folder, name and capabilities, so a new capability asks again (EP5).

`models.choose {question, choices, items}` (permission `models`; HU201): a small model picks one of at most 24 `choices` for each of at most 20 `items`, each a `text` or an `ask` id `history.read` returned (capability `history`; the Daemon adds the first 600 characters of its message and its marks). It runs through the user's Claude Code, or agy's print mode only when Claude Code is not signed in, with no tool allowed and the items given as data. The answer holds a `choice` (or none) for each item, a `reason` of at most 120 characters for text items, the `status` (`answered`, `failed` after one retry, or `no-engine` at once) and the `calls` made. One such call runs at a time for all Extensions, text items first.

## On and off

An Extension that declares `settings`, or ships inside the App, has a switch on its Project settings page: it is off in each Project until turned on there, and turning it on approves what it `uses` (HU9, JR22). Any other installed Extension loads in every Project.

## Skills

An Extension folder may hold `skills/<name>/SKILL.md` (HU72). Each Agent roundup starts in a Project where the Extension is on gets those skills, named `<extension>:<name>` (`hum:hum`), through the extras plugin folder (LC7). Where it is off, the Agent gets none. They are never copied into the user's `~/.claude/skills`.

## Shape

- `$` — engine handle for permitted calls: `$.agents`, `$.rail.tree`, `$.messages.send`, `$.todos`, `$.pads`, `$.bus`, `$.ui`, `$.store`, `$.clock`.
- `e` — `{ name, args }`, the action request as plain data.
- `next(e)` passes on. `next({...e, changed})` rewrites what later Hooks see. Returning without `next` answers for yourself.
- Results: `{ done: true }` completes the action; `{ deny: "cause" }` refuses it. A `rup` command may add `say`: `{ done: true, say: "text" }` prints `text` to its caller (JR18).
- `register(on, hello, $)`: `hello` is the host's first line and stays second; `$` is the same handle the Hooks get, so `await $.todos.list(...)` works before `register` returns, under the same permission gates as from a Hook.
- Registration: `on("action", { name, label, args? }, hook)`.
- Hot reload on save: the host starts a new child and publishes its actions only after registration succeeds. A bad save keeps the last good registration. State lives in `$.store`, persisted per Extension.
- A throwing runtime Hook is skipped (fail open), raising one `extension.problem`. `.catch` can answer in its place.
- An Extension ignores unknown events, fields and frames (EP4). Only the current interface exists: there is no v2, and no older version is promised to load (EP3).

```ts
export function register(on) {
  on("action", { name: "user.check", label: "Check" }, async ($) => {
    await $.todos.create({ title: "Check the result" });
    return { done: true };
  });
}
```

## Where Extensions run

Each Extension is a child process of `rupd` running its `module` with the owner's `node`, trusting the system's certificates and using the Daemon's `HTTPS_PROXY` and `NO_PROXY` (JR25), started by the Extension host (`crates/rupd`, `src/extensions/`) after the Daemon serves its socket. Extensions are folders in `~/.roundup/extensions/`; a Project folder never loads code. `rupd` enforces `permissions` (`agents`, `todos`, `pads`, `bus`, `ui`, `store`, `clock`) on the child's calls. `agents` also covers `$.rail.tree` and a `note` to an Agent by `$.messages.send` (JR30). `packages/contracts/generated/extension/` holds every frame, and an Extension or host ignores an event, frame or field it does not know. A load failure ends the new child only and raises one `extension.problem` (a Toast). Acceptance: `scenarios/user-actions.md`.

## User actions

`on("action", { name, label, args? }, hook)` declares a named action. It is listed after the built-in ones by `action.list`, shown in the Switcher when it needs no argument, and run with `rup do <name>`. A name never takes a built-in one.

### `rup` commands (HU61)

`commands: [{ name, summary, args? }]` in the manifest makes `rup <extension> <name> [--<arg> <value>]...` run the action `<extension>.<name>` as the caller, an Agent included; `args` are the action's arguments as `rup actions` lists them, and the manifest's replace those `register` declared. `action.list` rows of such an action carry the `summary`, which `rup help` and `rup help <extension>` print. `rup` reads them with `action.list {extensionsOnly: true}`, which lists only Extension commands and never asks the App, so a command and its help work with the App closed. Where the Extension is off in the Project or not loaded, the command exits 1 naming it; a missing or unknown argument exits 2 with the command's usage. An Extension that declares `commands` and is named as a built-in `rup` command (`todo`, `pad`, `ci`, …) is refused at load with one `extension.problem`; a command with no `<extension>.<name>` action in `register` raises one.

## Hooks

| Concern | Hook | Returns |
|---|---|---|
| User action | `action {name, label, args?}` | `{done}` / `{deny}`; `next(e)` continues the chain |
| Agent the Extension started | `agent {agent, event, result, cause?, waitingOn?}`, only for an Extension that holds `todos.own` | nothing |

The `agent` frame's `event` is `idle`, `ended` or `stalled` (HU140). `idle` waits until the Agent has no open work (a wake, a question, a Todo blocker, a background shell or Agent, a running child) and, if it had some, has stayed idle for 10 s; `ended` is never held. `stalled` is sent once per stall with a `cause`: `never-started`, `asking-at-startup`, `quiet`, or `waiting` (ten awake minutes with no signal from the Agent or any Agent it waits on; `waitingOn` names what it waits on). A signal from the Agent ends the stall.

A Todo's `todo` frame also has the event `pr` (HU148, HU149), sent to the Extension that owns the Todo, or whose question on it is open, for the pull request linked with `todo.update {pr}`. It carries `pr`: `{number, head, state, approved, passed, failed: [{name, link}], running, changes, mergedAt?}`. `state` is the first that fits of `conflicts`, `behind`, `failed`, `changes`, `waiting` (a draft is `waiting`), or `merged` or `closed` when the pull request ended; `passed`, `failed` and `running` name the base's required checks (every check when it requires none); `changes` links each review that asked for changes and its reviewer has not replaced. A frame goes only when it differs from the last one for that Todo, and an end goes once and waits for an Extension that is down, across a restart of the Daemon. The same watch serves an Agent's own pull request notes, and no poll runs in the Extension.

## Provenance

`rupd` records calls with `actor` (`{kind:"user"|"agent"|"ext", id, parent}`) in the append-only Touch log. An Extension's permitted calls retain its identity and authority.

## Panels

An Extension granted `panel` draws a panel at the centre of its own Mode on the Rail, in roundup's own components; no webview, iframe or HTML. The contract is `crates/contracts/src/extension.rs`.

- **Frames.** The Extension sends `show {ask, panel}` and `health {note}` (at most 80 characters, shown on its node). roundup sends `hello {offers, granted, components}` first, then `shown {ask, render}` or `shown {ask, refused: {code, cause}}`, `click {id, render, element, action, args, inputs, by: "user", via: "app"}`, `stop {reason}` and, to an Extension granted `asks`, `ask {id, text, item?, by: "user", via: "app"}`. A frame that needs a capability goes only to an Extension granted it.
- **Components.** `stack`, `heading`, `text`, `row`, `chip`, `button` and `input`, then the further kinds the catalogue offers in `hello.components`. Text is plain and labels are capped. A button's action is `{name, args}`, or `{ask: {item}}`, which opens the Ask bar and sends no click.
- **Columns, menus, sheets.** `columns` lists titled columns of `card` ids, each with an optional status `glyph` and a count; a `card` has a title and a fixed row of `slots` (`text` or `chip`). A `wait-row` or `card` may carry a `menu` of `action`, `separator` and `submenu` items, opened by right-click or `M`; an item's `id` is the click's `element`. A button or menu action may name a `sheet`: the App opens it with its `fields` (`input` ids, each filled by `value`) and sends no click until Send, which fires the sheet's `send` action once with the edited `inputs`. A `columns` may name a `drop` action: dragging a card onto another column sends one click of it with `card` and `column` in its `args` (EP33). Menu, sheet and peek are overlays that move nothing (EP30–EP32).
- **Header, switches, lists.** `header` is one line that never wraps: a `mark`, a `title`, a `note`, then `segments` and `button` ids at its `start` and `end`. `segments` is a switch of which one is on. `list` holds `list-row`s with a tick box, an `id`, a title and slots in fixed columns. A slot's `look` (`id`, `pill`, `person`, `stage`, `dot`) says how its text reads; `columns` may carry an `aside` of counts. A `card` or `list-row` may carry a `peek` that Space shows. A `key` on a button, segment or menu action is the letter that presses it (not `J`, `K`, `M` or `X`), and `key-hints` names the keys in one line at the foot (EP40–EP45).
- **Controls (HU202).** `select` (a `label`, a `name`, a `value`, `options` of `id` and `label`), `toggle` (a `label`, a `name`, `on`), `text-area` (a `label`, a `name`, a `value`, at most 8000 characters) and `progress` (`done`, `total`, a `label`) join `input` and `segments`. Each control sends one click of its `action` with its value as a string in `inputs[name]` (a `toggle` sends `true` or `false`; a `text-area` sends when it loses focus; the daemon refuses a longer one). A field the user is in keeps its text, cursor and focus across a redraw, and the App's copy wins until it is sent; the next drawing wins after that. A `button` or `segments` may be `off`, a `button` may be `main`, and a `segments` `value` may be empty so none is on. A `text` may be `quiet` or `error` and carry one `link`; a `facts` row's `link` and a `path` step's `note_link` draw a link in the label and the note; a `wait-row` may carry a `second` line, a `count` and an optional `icon`.
- **Path, facts, fold.** `path` draws steps in order, each with a `mark` (`done`, `now`, `now-yours`, `failed`, `next`, `optional`, `skipped`, `added`, `at-fault`), a `name`, an optional `link` (`text` and an `http(s)` `url` the App opens in the browser), `at` (a `time` the App formats, `now`, `you` or an `agent`), a `note` and an `action` that a click runs (sent as element `<path id>#<step index>`; a step with none is not pressed). `facts` holds rows of a `label`, a `value`, an `age` (a time the App formats) and a `tone`. `fold` is a `heading`, a `count` and the `wait-row`s under it; the App keeps it open or closed across redraws. A `wait-row` may carry a `mark` (drawn for the icon), a `sentence`, a `holder` and an `age` (HU154).
- **Split, steps that open (HU216).** `split` holds a `left` and a `right` list of element ids; a narrow panel shows one side with a way back, the same code as a list and its detail. A `path` step may carry an `id` (unique in the path; required with `children`), `children` (element ids drawn under it, `show` `always` or `open`, the default), `open` (hum's say; the App holds the step's state by `id` across drawings and the last of a press and a new `open` holds), a `button` (`label`, `action`, `after` `text` or `note`; its press is sent as `<path id>#<step index>`; a step has an `action` or a `button`, not both), a `file` (`text` and an absolute `path`) and the marks `skipped`, `added` and `at-fault`. The daemon refuses a `file` whose path is not inside the Project's folder (its Worktrees and git folder) or holds `.` or `..`; the App opens it as it opens a changed file.
- **Clicks.** The App sends `panel.click` on its attested connection (EP1). roundup passes a click once, only for the current render, and reads the action and args from the render it stored (EP9). The SDK acts only on its newest render and a click id it has not seen.
- **Secrets.** `$.settings.get()` shows a `secret` setting as `set` or `not set`, and a `headers` setting as its names. `$.settings.secret({ name })` reads the value, `null` when none is saved: call it when the feature that needs it runs, never in `register` (XM25).
- **Capabilities.** `service` makes rupd supervise the Extension (EP14); `agents.place` puts the Agents it starts under its Mode (EP13), and `agent.spawn`'s `group: {key, name}` sits them in one group on the Rail for each key, the group's name being the latest one passed; the group is a `group` node with `owner` the Extension's folder, the user cannot rename or remove it, it is listed only while an Agent in it is shown, and moving an Agent out leaves it there (HU150); the node's `short_names` start with the first words of the name that fit 24 characters, made at once, and one Haiku call for each key, which a failure never repeats, replaces them with up to three of different lengths, and `full_name` is the name passed (HU151); `agents.settings` lets it start Agents with Claude Code settings (EP7); `asks` lets an Ask to its Mode reach it (EP19). `hello.offers` states what roundup offers and `hello.granted` what the owner approved.
- **Decide.** `decide` lets the Daemon ask an Extension typed questions (ED1): `decide {id, point, state, questions}` (Choice, Score and yes/no) is answered by `decided {id, answers}` with probabilities and a confidence. Rules decide first; a middle-band answer, an error or a timeout keeps the rules' verdict, with one `extension.problem` only for a failure the Extension marks `fixable` (XM31). One toggle per decision point, each off by default and each with a shadow mode (ED3). The Daemon acts on the answer; the Extension sets no Kind, Weight, order or alert (ED8). With none, the built-in provider answers as today (ED9).
- **Jira.** `extensions/jira` (`uses: panel, service, agents.place`) draws one `header` and one of two views: the active Sprint as `columns` of `card`s, or the Backlog as a `list`. It reads Jira Cloud's REST API on the site, email and project key in its settings, signed with the API token of its `apiToken` secret, which the host keeps in the Keychain (XM6) and the Extension asks for with `$.settings.secret` on each read (XM25). A missing setting or a failed call is one `text` row naming it (JR1, JR2). The host sends no frame when the Mode is selected, so the Extension reads on its `jira.selected {selected}` action and then every 60 s while selected (JR9). The Filter and the Agent links are kept in `$.store` (JR6, JR8). A card or row menu moves a ticket (a Jira transition), adds a backlog row to the sprint, opens the ticket, or opens an editable sheet that starts an Agent or messages a live one; sending moves a To do ticket to In progress (JR10–JR15). A failed write is one `text` line in the panel. The backlog's "Ask an Agent to pull" sheet starts an Agent under the Mode with an editable prompt naming the sprint's points; `rup jira view|move|comment` read, move and comment on a ticket, and `rup jira pull <key>…` asks the owner one Todo question (`todos`) and adds the tickets only on a Yes (JR16–JR18). While selected, a ticket whose Agent's PR checks pass moves once to In review (JR19); nothing is raised outside the Mode and no ticket becomes a Todo (JR20, JR21).
- **Attention.** A panel raises no alert, Toast, badge, count or Inbox row, and shows no token, cost or cap numbers (EP10).

roundup proves a click came through roundup's window, not that your hand made it: any program you allowed to control your computer can click hum's buttons for you.

Acceptance: `scenarios/extension-panels.md`, `scenarios/extension-decide.md`.

## Out of scope

Other event sources, a registry and other vendors' adapters (`agentAdapters` stays the seam). GUI automation, Agents editing Extension files, and a replaced rupd or a hand-run Extension are policy, not features.
