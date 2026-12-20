import { isDoor } from "../state/doorNode";
import { appSettings } from "../settings/preferences";
import { createEffect, createRoot, lazy, untrack } from "solid-js";
import type { ActivationSource } from "../keys/registry";
import { copy } from "./copy";
import { watchApprovals } from "../extensions/approval";
import type { Actor } from "@contracts/Actor";
import type { Kind } from "@contracts/Kind";
import type { TodoRow } from "@contracts/todo/TodoRow";
import type { Unsubscribe } from "../app/seam";
import type { ConnectedProject } from "../state/connectedProject";
import type { Candidate } from "./queue";
import type { StateAlerts } from "../rail/stateAlerts";
import type { ProjectAlerts } from "../state/projectAlerts";
import type { Writing } from "../state/writing";

const TodoHost = lazy(() => import("../todos/TodoDrawer").then(module => ({ default: module.TodoHost })));

const TITLE_CHARS = 60;

const cut = (text: string): string => (text.length > TITLE_CHARS ? `${text.slice(0, TITLE_CHARS - 1)}…` : text);

const todoItem = (id: number) => `todo:${id}`;

const padItem = (name: string) => `pad:${name}`;

const agentItem = (id: string) => `agent:${id}`;

/** U410: the Events of one open Project that make a Toast, as Candidates. `select` is how a click reaches the Agent's row, `show` the Project's tab. */
export const watchProject = (connected: ConnectedProject, pushCandidate: (candidate: Candidate) => void, show: () => void, isActive: () => boolean, settleItem: (item: string) => void, alerts?: StateAlerts, suppress: (key: string) => void = () => {}, project: () => ProjectAlerts = () => "all", writing?: Writing, withdraw: (item: string) => void = () => {}): Unsubscribe => {
  const { rail, events, app, drawer } = connected;
  const deletedTodos = new Set<number>();
  const owned = (item: string) => JSON.stringify([connected.project.path, item]);
  const settle = (item: string) => settleItem(owned(item));
  const push = (candidate: Candidate) => pushCandidate({ ...candidate, key: owned(candidate.key), item: owned(candidate.item), project: connected.project.path });
  // The Kind each Agent last had, so a load or a repeat makes no Toast.
  const seen = new Map<string, Kind>(untrack(() => rail.nodes.flatMap((node) => (isDoor(node) && node.status ? [[node.id, node.status.kind] as const] : []))));

  const approvals = watchApprovals(connected, (extension, line) => { const item = `extension:${extension}:approval`; push({ key: item, item, kind: "error", name: extension, line, selected: false, open: () => null }); }, isActive);

  // U8668b: Agents whose Kind changed while the user was writing; U8668c raises each one's current state when writing ends.
  const waitingFor = new Set<string>();

  const stopFiltering = createRoot(dispose => {
    createEffect(() => writing?.active() ?? false, (active) => {
      if (active) return;

      const waiting = [...waitingFor];

      waitingFor.clear();
      waiting.forEach((id) => {
        const found = rail.nodes.find((each) => each.id === id);
        const node = found && isDoor(found) ? found : undefined;

        if (node?.status && node.alert_level !== "quiet") raise(id, node.status.kind, node.name);
      });
    });

    createEffect(() => rail.selected(), () => { writing?.switched(); }, { defer: true });

    // U8071: an alert waits for its Project's tab to be shown.
    let wasActive = untrack(isActive);

    createEffect(isActive, (active) => {
      if (active && !wasActive) approvals.refresh();
      wasActive = active;
    });

    createEffect(() => rail.nodes.filter((node) => node.alert_level === "quiet").map((node) => node.id), (quiet) => {
      for (const id of quiet) suppress(owned(id));
    });

    return dispose;
  });

  const raise = (id: string, kind: Kind, name: string, after?: Kind) => {
    const node = rail.nodes.find((each) => each.id === id);
    const selected = isActive() && rail.selected() === id;
    const raised = alerts?.changed({ key: owned(id), id, name, kind, after, selected, level: node?.alert_level ?? "default", project: project() });

    if (kind !== "needs-you" && kind !== "error") return;

    push({
      key: id,
      item: agentItem(id),
      kind,
      name,
      // U6249d: an error toast keeps the name and glyph; its cause shows once, on the Agent's own row.
      line: kind === "error" ? "" : copy.needsYou,
      selected,
      silent: raised !== undefined && !raised.chime,
      gone: () => !rail.nodes.some((each) => each.id === id),
      open: openAgent(id),
    });
  };

  const byAgent = (actor: Actor, item: string, line: string, open: Candidate["open"]): Candidate | null => {
    if (actor.kind !== "agent") return null;

    const found = rail.nodes.find((each) => each.id === actor.id);
    const node = found && isDoor(found) ? found : undefined;

    if (node?.alert_level === "quiet") {
      if (item.startsWith("todo:")) connected.held.retain({ agent: actor.id, name: node.name, kind: node.status?.kind ?? "working", line: node.status?.label ?? "", at: Date.now() });

      return null;
    }

    return {
      key: actor.id,
      item,
      kind: node?.status?.kind ?? "working",
      name: rail.nameOf(actor),
      line,
      selected: isActive() && rail.selected() === actor.id,
      gone: () => !rail.nodes.some((each) => each.id === actor.id) || (item.startsWith("todo:") && deletedTodos.has(Number(item.slice(5)))),
      // A Todo edit is no `needs-you` or `error`: a Project narrowed below `all` raises no Sound for it.
      silent: project() !== "all",
      open,
    };
  };

  const openAgent = (id: string) => () => {
    if (!rail.nodes.some((node) => node.id === id)) return null;

    show();
    rail.select(id);

    return null;
  };

  const openTodo = (id: number) => async (source: ActivationSource) => {
    let listed: TodoRow[] = [];

    try {
      listed = await app.rpc("todo.list", null);
    } catch (failure) {
      if (!(failure instanceof Error)) throw failure;

      return failure.message;
    }

    if (!listed.some((todo) => todo.id === id)) return null;

    show();
    drawer.open(() => <TodoHost id={id} />, source, { kind: "todo", project: connected.project.path });

    return null;
  };

  // MC40, MC41: a refused Config file is one Toast; the last good state stays.
  const stopConfig = events.subscribe((event) => {
    if (event.name !== "config.problem") return;

    const item = `config:${event.data.file}:${event.data.cause}`;

    push({ key: item, item, kind: "error", name: event.data.file, line: event.data.cause, selected: false, open: () => null });
  });

  /** U492c: a card for an Agent leaves with the state that raised it. */
  const withdrawUnlessRaised = (id: string, kind: string) => {
    if (kind !== "needs-you" && kind !== "error") withdraw(owned(agentItem(id)));
  };

  const stopEvents = events.subscribe((event) => {
    if (event.name === "agent.status") {
      const { id, status } = event.data;
      const before = seen.get(id);

      seen.set(id, status.kind);

      if (before === undefined || before === status.kind) return;

      withdrawUnlessRaised(id, status.kind);

      const node = rail.nodes.find((each) => each.id === id);

      if (node?.alert_level === "quiet") {
        const choice = status.kind === "idle" ? null : appSettings().stateAlerts[status.kind];

        if (choice?.alert || choice?.sound || choice?.badge || status.kind === "needs-you" || status.kind === "error") {
          connected.held.retain({ agent: id, name: node.name, kind: status.kind, line: status.label, at: Date.now() });
        }

        return;
      }

      if (writing?.active()) {
        waitingFor.add(id);

        return;
      }

      raise(id, status.kind, node?.name ?? id, before);
    } else if (event.name === "extension.problem") {
      // UA11: one Toast per problem, whatever the Switcher shows.
      const item = `extension:${event.data.extension}:${event.data.cause}`;

      push({ key: item, item, kind: "error", name: event.data.extension, line: event.data.cause, selected: false, open: () => null });
    } else if (event.name === "todo.deleted") {
      deletedTodos.add(event.data.id);
      settle(todoItem(event.data.id));
    } else if (event.name === "pad.deleted") {
      settle(padItem(event.data.name));
    } else if (event.name === "todo.updated" && event.actor.kind === "user") {
      settle(todoItem(event.data.id));
    } else if (event.name === "pad.changed" && event.actor.kind === "user") {
      settle(padItem(event.data.name));
    } else if (event.name === "todo.updated" && event.data.creator.kind === "user") {
      const candidate = byAgent(event.actor, todoItem(event.data.id), copy.changedTodo(cut(event.data.title)), openTodo(event.data.id));

      if (candidate) push(candidate);
    }
  });

  return () => { stopConfig(); stopEvents(); stopFiltering(); approvals(); };
};
