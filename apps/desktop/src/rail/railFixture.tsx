import type { RailStorage } from "../state/railStorage";
import { ToastHost } from "../testing/toastHost";
import { fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach } from "vitest";
import { createSignal, flush, Show, type Accessor } from "solid-js";
import type { TreeItemData } from "@ui-sdk/solid/tree";
import type { DaemonExit } from "../app/seam";
import type { Machine } from "@contracts/machine/Machine";
import type { Pad } from "@contracts/pad/Pad";
import type { RailNode } from "@contracts/agent/RailNode";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import { createFakeApp } from "../testing/fakeApp";
import { info, NOW } from "../testing/nodes";
import { ConnectedProjectContext, connectProject } from "../state/connectedProject";
import { DrawerHost } from "../drawer/DrawerHost";
import { Pane } from "../terminal/Pane";
import { fakeEmulators } from "../terminal/paneHarness";
import type { EmulatorFactory } from "../terminal/emulator";
import { createDockBadge } from "./DockBadge";
import { attentionHolders } from "./attention";
import { ProjectSettingsView } from "./ProjectSettings";
import { Rail } from "./Rail";
import type { AskRouting } from "../state/asks";

afterEach(() => {
  for (const key of Object.keys(localStorage)) if (key.startsWith("roundup:drafts:")) localStorage.removeItem(key);
});

export const exitedTerminal = (id: string, exit_code: number | null): TerminalInfo =>
  info(`t-${id}`, { running: false, exit_code });

type RailNeighbors = { autofold?: true; routing?: AskRouting; pane?: true | EmulatorFactory; drawer?: boolean; undoToasts?: true; machines?: Machine[] };

export const mountRail = async (
  tree: RailNode[],
  terminals: TerminalInfo[] = [],
  daemonExit: Accessor<DaemonExit | null> = () => null,
  reducedMotion: () => boolean = () => false,
  neighbors: RailNeighbors = {},
  pads: Pad[] = [],
  project = { name: "p", path: "/p" },
  setup?: (app: ReturnType<typeof createFakeApp>) => void,
  storage?: RailStorage,
) => {
  const app = createFakeApp();
  app.handlers["rail.tree"] = () => tree;
  app.handlers["terminal.list"] = () => terminals;
  app.handlers["pad.list"] = () => pads;
  app.handlers["machine.list"] = () => ({ machines: neighbors.machines ?? [], version: "0.1.21" });
  app.handlers["phone.hidden"] = () => [];
  setup?.(app);

  const createEmulator = neighbors.pane === true ? fakeEmulators().factory : neighbors.pane;
  const [now, setNow] = createSignal(NOW);
  // oxlint-disable-next-line solid/reactivity -- as before: the Accessors are read inside the connected project
  const connected = await connectProject(app, project, reducedMotion, now, daemonExit, storage, undefined, undefined, undefined, neighbors.routing);
  await connected.rail.settled();

  if (neighbors.autofold !== true && storage === undefined) for (const id of connected.rail.collapsed()) connected.rail.toggleCollapsed(id);

  render(() => {
    connected.worktrees.watch(() => true);
    connected.machines.watch(() => true);
    createDockBadge({ app, rails: () => [{ alerts: "all", nodes: attentionHolders(connected.rail.nodes, connected.rail.terminals(), connected.rail.dismissed) }], onFailure: () => {} });

    return (
      <ToastHost undo={neighbors.undoToasts ? connected.drafts.undo : undefined}><ConnectedProjectContext value={connected}>
        <Rail />
        <Show when={neighbors.pane}>
          <Pane createEmulator={createEmulator} />
        </Show>
        <ProjectSettingsView />
        <Show when={neighbors.drawer}>
          <DrawerHost drawer={connected.drawer} reducedMotion={reducedMotion} />
        </Show>
      </ConnectedProjectContext></ToastHost>
    );
  });

  return { app, rail: connected.rail, connected, setNow: (value: number) => { setNow(value); flush(); } };
};

export const itemOf = (name: string): HTMLElement => {
  const rail = screen.getByRole("tree", { name: "Rail" }).closest<HTMLElement>(".rail") ?? document.body;
  const row = within(rail).getAllByText(name).map(hit => hit.closest<HTMLElement>("[role=treeitem]")).find(Boolean);

  if (!row) throw new Error(`no row for ${name}`);

  return row;
};

export const rowOf = itemOf;

export const itemValues = (items: readonly TreeItemData[]): string[] => items.flatMap(item => [item.value, ...itemValues(item.children ?? [])]);

export const rowGlyph = (name: string): HTMLElement => {
  const glyph = rowOf(name).querySelector<HTMLElement>(".glyph");

  if (!glyph) throw new Error(`no glyph on ${name}`);

  return glyph;
};

export const rowNames = (): string[] =>
  screen.getAllByRole("treeitem").filter((row) => row.hasAttribute("data-id") && !row.dataset.id?.startsWith("fold:")).map((row) => row.querySelector(".name")?.textContent ?? "");

export const tabbableRows = (): HTMLElement[] =>
  [...document.querySelectorAll<HTMLElement>('[role="tree"] [role="treeitem"]:not(.section-head)')].filter((row) => row.tabIndex === 0);

export const railCallsTo = (app: ReturnType<typeof createFakeApp>, method: string) =>
  app.calls.filter((call) => call.method === method).map((call) => call.params);

export const chord = (key: string): void => {
  fireEvent.keyDown(document, { key, metaKey: true });
};

export const pinnedAdd = (): HTMLElement => screen.getByRole("button", { name: "Create" });

export const settled = (): Promise<void> => new Promise((resolve) => setTimeout(resolve));

export const chooseAction = async (app: ReturnType<typeof createFakeApp>, name: string, label: string) => {
  fireEvent.contextMenu(rowOf(name), { clientX: 1, clientY: 1 });
  await app.pickMenu(label);
};

export const resumeRow = (name: string): void => {
  const play = within(rowOf(name)).getAllByRole("button").find(b => b.querySelector(".lucide-play"));

  if (!play) throw new Error(`No play icon on row ${name}`);
  fireEvent.click(play);
};

export const chooseFooter = async (name: "Agent" | "Workstream" | "Mode"): Promise<void> => {
  fireEvent.click(await screen.findByRole("button", { name: "Create" }));
  const item = await screen.findByRole("menuitem", { name: new RegExp(`^${name}`) });
  fireEvent.click(item);
  await waitFor(() => { if (screen.queryByRole("menu")) throw new Error("Creation menu remains open"); });
};
