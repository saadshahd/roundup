import { createMemo, onCleanup, untrack } from "solid-js";
import type { App } from "../app/seam";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import { revealTerminal } from "../bubbles/places";
import { modalOpen } from "../keys/registry";
import type { ConnectedProject } from "../state/connectedProject";
import { nextInQueue, queueEntries, type QueueItem } from "./attention";
import { canLater, snooze, snoozeEntry } from "./later";
import { settleOf } from "./settle";
import { contextMenu } from "../ui/contextMenu";
import type { RowHistory } from "./rowHistory";

type Tabs = {
  tabs: () => readonly { project: { path: string; name: string } }[];
  active: () => string | null;
  select: (path: string) => void;
};

export const createNextAction = (props: {
  app: Pick<App, "onDockReopen" | "showContextMenu">;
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

  const pick = (item: QueueItem) => {
    if (!modalOpen()) arrive(item.path, item.node.id);
  };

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

  const historyOf = ({ drafts }: ConnectedProject): RowHistory => ({ lately: () => {}, record: (name, back, again) => drafts.undo.recordRow({ name, back, again }, "rail") });

  const done = (item: QueueItem) => {
    const connection = props.connectionOf(item.path);

    return connection ? settleOf(connection.app, connection.rail, historyOf(connection), [item.node]) : undefined;
  };

  const later = (item: QueueItem, x: number, y: number) => {
    const connection = props.connectionOf(item.path);

    if (connection && canLater(item.node)) void contextMenu(props.app, snoozeEntry(connection.rail, [item.node], Date.now(), until => void snooze(connection.app, connection.rail, historyOf(connection), [item.node], until)).flatMap(entry => entry.children ?? []), x, y);
  };

  onCleanup(untrack(() => props.app.onDockReopen(() => untrack(goNext))));

  return { entries, queue, current, arrive, pick, openTerminal, goNext, done, later };
};
