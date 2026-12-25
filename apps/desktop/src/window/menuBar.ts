import { plainFailure } from "../app/refusalCopy";
import { copy, menuBarCopy } from "./copy";
import type * as Solid from "solid-js";
import type { ConnectedProject, createProjectDrafts } from "../state/connectedProject";
import type { OpenTab } from "../state/projects";
import type { App, MenuBar, MenuItem } from "../app/seam";
import { captureActions } from "../keys/registry";
import { CHORDS, LEADER, leaderKeys, shortcutLabel } from "../keys/chords";
import { historyRegion, isTextEntry } from "../keys/focus";
import type { Kind } from "@contracts/Kind";
import { doorAttempt, doorStatus } from "../state/doorNode";
import { attentionList, raisesAttention } from "../rail/attention";
import { nameOf, revealTerminal } from "../bubbles/places";
import { statusText } from "../terminal/programStatus";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";

const graphemes = new Intl.Segmenter(undefined, { granularity: "grapheme" });

const HOUR = 3_600_000;

const stateOf = (kind: Kind, waiting: boolean): "needs-you" | "error" | "ready" => (!waiting ? "ready" : kind === "error" ? "error" : "needs-you");

const sentence = (text: string) => {
  const [first, ...rest] = [...graphemes.segment(literal(text).replaceAll("-", " "))].map(part => part.segment);

  return first === undefined ? "" : first.toUpperCase() + rest.join("");
};

const literal = (text: string) => text.replace(/[\r\n\u2028\u2029]+/g, " ");


const short = (text: string) => {
  const parts = [...graphemes.segment(literal(text))].map(part => part.segment);

  return parts.length > 24 ? parts.slice(0, 23).join("") + "…" : parts.join("");
};

const actionKey = (action: MenuBar["entries"][number]["action"]): readonly string[] =>
  action?.kind === "agent" ? [action.kind, action.path, action.agent] : action?.kind === "terminal" ? [action.kind, action.path, action.terminal] : [action?.kind ?? ""];

const sameEntries = (a: MenuBar["entries"], b: MenuBar["entries"]) => a.length === b.length && a.every((x, i) => {
  const y = b[i]!;
  const [left, right] = [actionKey(x.action), actionKey(y.action)];

  return x.label === y.label && x.subtitle === y.subtitle && x.state === y.state && x.head === y.head && x.since === y.since
    && left.length === right.length && left.every((part, at) => part === right[at]);
});

const samePresentation = (a: MenuBar, b: MenuBar) => a.mark === b.mark && sameEntries(a.entries, b.entries) && sameEntries(a.dock, b.dock);

export const watchMenuBar = (options: {
  solid: Pick<typeof Solid, "createEffect" | "createMemo" | "createSignal" | "onCleanup">;
  app: App;
  tabs: () => OpenTab[];
  connection: (path: string) => ConnectedProject | undefined;
  select: (path: string, agent: string | null) => void;
  open: () => void;
  fail: (message: string | null) => void;
  hide: (cause: string) => void;
}) => {
  const { createEffect, createMemo, createSignal, onCleanup } = options.solid;
  const [turn, setTurn] = createSignal(0);
  const waitingSince = new Map<string, { kind: Kind; attempt: string | null; since: number }>();

  const presentation = createMemo((): MenuBar => {
    turn();
    const tabs = options.tabs();
    const current = new Set<string>();

    const rows = tabs.flatMap(tab => {
      const connection = options.connection(tab.project.path);

      if (!connection || tab.exit) return [];

      const attention = attentionList(connection.rail.nodes, connection.rail.terminals(), connection.rail.dismissed);
      const waitingNodes = new Set(attention.flatMap(entry => entry.kind === "agent" ? [entry.node.id] : []));
      const project = tabs.length > 1 ? literal(tab.project.name) : null;

      const terminalRows = attention.flatMap(entry => entry.kind !== "terminal" ? [] : [{
        path: tab.project.path, id: `terminal:${entry.terminal.id}`, action: { kind: "terminal" as const, path: tab.project.path, terminal: entry.terminal.id }, waiting: true, since: entry.status.since,
        state: stateOf(entry.status.kind, true), label: literal(nameOf(entry.terminal)), subtitle: menuBarCopy.subtitle(short(statusText(entry.status)), project),
      }]);

      return [...terminalRows, ...connection.rail.nodes.flatMap(node => {
        const status = doorStatus(node);

        if (!status || !raisesAttention(node)) return [];

        const waiting = waitingNodes.has(node.id);
        const publication = connection.unseen.publicationAt(node.id);
        const finish = connection.unseen.of(node.id);
        const ready = finish || publication !== null;
        const key = JSON.stringify([tab.project.path, node.id]);
        current.add(key);

        const prior = waitingSince.get(key);

        if (!waiting) waitingSince.delete(key);
        else if (prior?.kind !== status.kind || prior?.attempt !== doorAttempt(node)) waitingSince.set(key, { kind: status.kind, attempt: doorAttempt(node), since: status.since });

        if (!waiting && !ready) return [];

        const since = waiting ? waitingSince.get(key)!.since : Math.max(finish ? connection.unseen.finishAt(node.id) : 0, publication ?? 0);

        return [{ path: tab.project.path, id: node.id, action: { kind: "agent" as const, path: tab.project.path, agent: node.id }, waiting, since, state: stateOf(status.kind, waiting),
          label: sentence(node.name), subtitle: menuBarCopy.subtitle(short(status.label), project) }];
      })];
    }).sort((a, b) => Number(b.waiting) - Number(a.waiting)
      || (a.waiting ? a.since - b.since : b.since - a.since)
      || (a.path < b.path ? -1 : a.path > b.path ? 1 : 0)
      || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));

    for (const key of waitingSince.keys()) {
      if (!current.has(key)) waitingSince.delete(key);
    }

    const now = Date.now();
    const shown = rows.filter(row => row.waiting || now - row.since <= HOUR);
    const earlier = rows.length - shown.length;

    const fresh = shown.filter(row => !row.waiting).map(row => row.since + HOUR + 1 - now);

    if (fresh.length) {
      const timer = setTimeout(() => setTurn(count => count + 1), Math.min(...fresh));
      onCleanup(() => clearTimeout(timer));
    }

    const known = tabs.every(tab => !tab.exit && options.connection(tab.project.path)?.rail.treeKnown());

    const entries = (limit: number): MenuBar["entries"] => {
      const result: MenuBar["entries"] = [];
      let group: boolean | undefined;

      for (const row of shown.slice(0, limit)) {
        if (group !== row.waiting) result.push({ label: row.waiting ? menuBarCopy.waiting : menuBarCopy.ready, head: true, action: null });
        group = row.waiting;
        result.push({ label: row.label, subtitle: row.subtitle, state: row.state, since: row.since, action: row.action });
      }

      if (shown.length === 0 && known) result.push({ label: menuBarCopy.empty, action: null });

      if (earlier > 0) result.push({ label: menuBarCopy.earlier(earlier), action: { kind: "open" } });

      if (shown.length > limit) result.push({ label: menuBarCopy.more(shown.length - limit), action: { kind: "open" } });
      result.push({ label: menuBarCopy.open, action: { kind: "open" } });

      return result;
    };

    return { mark: rows.some(row => row.waiting) ? "waiting" : rows.length ? "ready" : "empty", entries: entries(7), dock: entries(5) };
  }, { equals: samePresentation });

  const failure = createMemo(() => options.tabs().map(tab => options.connection(tab.project.path)?.unseen.publicationFailure()).find(Boolean) ?? null);

  createEffect(presentation, menu => {
    void options.app.setMenuBar(menu).then(() => options.fail(failure()), error => options.hide(String(error)));
  });

  createEffect(failure, (line, previous) => {
    if (previous !== undefined || line !== null) options.fail(line);
  });

  const stop = options.app.onMenuBarAction(action => {
    if (action.kind === "failure") { options.hide(action.message);

 return; }

    options.open();

    if (action.kind === "terminal") {
      const rail = options.tabs().some(tab => tab.project.path === action.path) ? options.connection(action.path)?.rail : undefined;
      const terminal = rail?.terminals().find(each => each.id === action.terminal);

      if (rail && terminal) {
        options.fail(null);
        options.select(action.path, terminal.owner === action.path ? null : terminal.owner);
        queueMicrotask(() => revealTerminal(rail, action.path, terminal));
      }
    }

    if (action.kind === "agent") {
      const rail = options.connection(action.path)?.rail;

      if (options.tabs().some(tab => tab.project.path === action.path) && rail?.nodes.some(node => node.id === action.agent)) {
        options.fail(null);
        options.select(action.path, action.agent);
      }
    }

    void options.app.showWindow().catch(error => options.hide(String(error)));
  });

  onCleanup(stop);
};

type TodoUndo = ReturnType<ReturnType<typeof createProjectDrafts>>["undo"];

export const undoAction = (history: TodoUndo | null, redo: boolean, focus: Element | null) => {
  const region = historyRegion(focus);

  return {
    available: history !== null && !history.pending() && (redo ? history.redoAvailable(region) : history.available(region)),
    label: history ? (redo ? history.redoLabel(region) : history.undoLabel(region)) : redo ? copy.redo : copy.todoUndo,
    run: () => { void (redo ? history!.redo(region) : history!.undo(region)); },
  };
};

export const projectMenuItems = (focus: Element | null, connected: boolean, history: TodoUndo | null): MenuItem[] => {
  const actions = captureActions(focus);

  return [
    ...(!isTextEntry(focus) ? ["⌘Z", "⇧⌘Z"].map(keys => {
      const undo = undoAction(history, keys === "⇧⌘Z", focus);

      return { id: `action:chord:${keys}`, label: undo.label, shortcut: keys, group: "edit" as const, enabled: connected && undo.available };
    }) : []),
    ...[
      ...(["agent.new", "agent.new-with-prompt", "workstream.new", "mode.new", "terminal.new", "todo.capture"] as const).map(name => CHORDS[name]),
      LEADER["leader.changes"],
      LEADER["leader.project"],
      CHORDS["project.choose-folder"],
    ].map((row, index): MenuItem => {
      const action = actions.find(action => action.name === row.name && action.available());

      return {
        id: action?.value ?? `action:${"press" in row ? "leader" : "chord"}:${row.keys}`,
        label: copy.projectMenuLabel(row.name, row.what),
        shortcut: "press" in row ? leaderKeys(row) : action?.press ? shortcutLabel(action.press) : row.keys,
        group: index < 6 ? "create" : "navigate",
        enabled: connected && action !== undefined,
      };
    }),
  ];
};

export const createMenuWriter = (app: Pick<App, "selectProjectMenu">, fail: (message: string) => void) => {
  let writing = false;
  let written: unknown;

  return async (latest: () => { path: string | null; items: MenuItem[] }) => {
    if (writing) return;
    writing = true;

    try {
      while (written !== latest()) {
        const next = latest();
        written = next;
        await app.selectProjectMenu(next.path, next.items);
      }
    } catch (error) { fail(error instanceof Error ? plainFailure(error) : String(error)); }
    finally { writing = false; }
  };
};
