import { createMemo, onCleanup, untrack } from "solid-js";
import type { App } from "../app/seam";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import { revealTerminal } from "../bubbles/places";
import { modalOpen } from "../keys/registry";
import type { ConnectedProject } from "../state/connectedProject";
import { failureOf } from "../app/failureOf";
import { markDoneOf, nextInQueue, queueEntries, type QueueItem } from "./attention";
import { snoozePresets } from "./snooze";

type Tabs = {
  tabs: () => readonly { project: { path: string; name: string } }[];
  active: () => string | null;
  select: (path: string) => void;
};

export const createNextAction = (props: {
  app: Pick<App, "onDockReopen">;
  projects: Tabs;
  connectionOf: (path: string) => ConnectedProject | undefined;
  leaveSettings: () => void;
}) => {
  const sources = createMemo(() =>
    props.projects.tabs().flatMap((tab) => {
      const rail = props.connectionOf(tab.project.path)?.rail;

      return rail
        ? [
            {
              path: tab.project.path,
              name: tab.project.name,
              nodes: rail.nodes,
              terminals: rail.terminals(),
              dismissed: rail.dismissed,
            },
          ]
        : [];
    }),
  );

  const entries = createMemo(() => queueEntries(sources()));

  const queue = createMemo(() =>
    entries().filter((entry): entry is QueueItem => entry.kind === "agent"),
  );

  const arrive = (path: string, id: string | null) => {
    props.leaveSettings();
    props.connectionOf(path)?.settingsView.close(false);
    props.connectionOf(path)?.rail.select(id, "open");
    props.projects.select(path);
  };

  const openTerminal = (path: string, terminal: TerminalInfo) => {
    props.leaveSettings();
    props.connectionOf(path)?.settingsView.close(false);
    props.projects.select(path);
    const rail = props.connectionOf(path)?.rail;

    if (rail) queueMicrotask(() => revealTerminal(rail, path, terminal));
  };

  /** NJ2, NQB2: the Next slot's arrival; does nothing while a modal layer is open. */
  const pick = (item: QueueItem) => {
    if (!modalOpen()) arrive(item.path, item.node.id);
  };

  /** NQB2: the queued Agent now selected in the active Project, if any. */
  const current = createMemo(() => {
    const active = props.projects.active();
    const id = active ? (props.connectionOf(active)?.rail.selected() ?? null) : null;

    return queue().find((item) => item.path === active && item.node.id === id) ?? null;
  });

  const goNext = () => {
    const at = current();
    const item = nextInQueue(queue(), { path: at?.path ?? null, id: at?.node.id ?? null });

    if (item) pick(item);
  };

  /** NQB1: off the queue until the Agent's next ask, through the dismissed set Mark done uses (U7915d, U7915e). */
  const dismiss = (item: QueueItem) => props.connectionOf(item.path)?.rail.dismiss(item.node);

  const done = (item: QueueItem) => {
    const rail = props.connectionOf(item.path)?.rail;

    return rail ? markDoneOf(rail, item.node) : undefined;
  };

  /** NQB1: the Snooze picker's 3-hour preset in one move; a refused call shows on the Agent's row. */
  const snooze = (item: QueueItem) => {
    const connection = props.connectionOf(item.path);
    const until = snoozePresets(Date.now())[0]?.until;

    if (!connection || until === undefined) return;
    void failureOf(() => connection.app.rpc("agent.snooze", { id: item.node.id, until })).then((message) => {
      if (message !== null) connection.rail.commandFailure.show(message, item.node.id);
    });
  };

  onCleanup(untrack(() => props.app.onDockReopen(() => untrack(goNext))));

  return { entries, queue, current, arrive, pick, openTerminal, goNext, dismiss, done, snooze };
};
