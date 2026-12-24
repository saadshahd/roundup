import { padReadStorage } from "../pads/padRead";
import { useBrowserStorage } from "../state/storage";
import { render, screen, waitFor, within } from "@solidjs/testing-library";
import type { RailNode } from "@contracts/agent/RailNode";
import { expect } from "vitest";
import { App } from "../App";
import { createFakeApp } from "../testing/fakeApp";
import { fakeEmulators } from "../terminal/paneHarness";
import type { FakeApp } from "../testing/fakeApp";

export const path = (name: string): string => `/Users/me/${name}`;

export const renderTabs = (trees: Record<string, RailNode[]>, keepStorage = false, clock = () => 0, stopped: readonly string[] = [], preset?: (app: FakeApp) => void) => {
  if (!keepStorage) window.localStorage.clear();
  useBrowserStorage(window.localStorage);

  const app = createFakeApp();
  const names = Object.keys(trees);

  for (const name of names) app.add(path(name));

  for (const name of stopped) app.exitDaemon({ code: null }, path(name));

  for (const name of names) padReadStorage(path(name)).write({});

  for (const name of names) {
    const daemon = app.of(path(name));

    daemon.handlers["rail.tree"] = () => trees[name] ?? [];
    daemon.handlers["terminal.list"] = () => [];
  }

  preset?.(app);

  const view = render(() => <App app={app} reducedMotion={() => false} clock={clock} createEmulator={fakeEmulators().factory} />);

  return { app, view };
};

export const openTabs = async (trees: Record<string, RailNode[]>, keepStorage = false, clock?: () => number, stopped: readonly string[] = [], preset?: (app: FakeApp) => void) => {
  const opened = renderTabs(trees, keepStorage, clock, stopped, preset);

  await waitFor(() => expect(projectTabs().map((tab) => tab.getAttribute("aria-busy"))).toEqual(Object.keys(trees).map(() => "false")));

  await (await import("../rail/railFixture")).settled();
  await (await import("../testing/showEverything")).openFoldedRail();

  return opened;
};

export const tab = (name: string): HTMLElement => within(projectTablist()).getByRole("tab", { name: new RegExp(`^${name}`) });

export const header = (): HTMLElement => screen.getByRole("region", { name: "Rail" });

export const rowSelected = (id: string): string | null => document.querySelector(`[role=treeitem][data-id="${id}"]`)?.getAttribute("aria-selected") ?? null;

export const treeOf = (app: FakeApp, name: string, nodes: RailNode[]) => {
  app.of(path(name)).handlers["rail.tree"] = () => nodes;
};

export const changed = async (app: FakeApp, name: string) => {
  const { event } = await import("../testing/nodes");

  app.of(path(name)).emit(event({ name: "rail.changed" }));
};

export const projectTablist = (): HTMLElement => screen.getByRole("tablist", { name: "Projects" });

export const projectTabs = (): HTMLElement[] => within(projectTablist()).queryAllByRole("tab");
