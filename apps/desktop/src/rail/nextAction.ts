import { createMemo, onCleanup, untrack } from "solid-js";
import type { App } from "../app/seam";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import { revealTerminal } from "../bubbles/places";
import { modalOpen } from "../keys/registry";
import type { ConnectedProject } from "../state/connectedProject";
import { nextInQueue, queueEntries, type QueueItem } from "./attention";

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

  const goNext = () => {
    if (modalOpen()) return;

    const active = props.projects.active();

    const item = nextInQueue(queue(), {
      path: active,
      id: active ? (props.connectionOf(active)?.rail.selected() ?? null) : null,
    });

    if (item) arrive(item.path, item.node.id);
  };

  onCleanup(untrack(() => props.app.onDockReopen(() => untrack(goNext))));

  return { entries, queue, arrive, openTerminal, goNext };
};
