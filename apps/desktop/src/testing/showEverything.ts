import type { RailNode } from "@contracts/agent/RailNode";
import type { ConnectedProject } from "../state/connectedProject";
import { SCOPE_ROW, workstream } from "./nodes";

export const withScopeRow = (nodes: readonly RailNode[]): RailNode[] => [...nodes, workstream(SCOPE_ROW, { name: "scope", order: 999 })];

export const showEverything = async (connected: ConnectedProject): Promise<void> => {
  await connected.rail.settled();
  connected.rail.select(null);
};

export const showEverythingInApp = async (_name = /backend/, tab: "Todos" | "Pads" = "Todos"): Promise<void> => {
  const { fireEvent, screen, waitFor } = await import("@solidjs/testing-library");
  const { showPadsSearch, showShelfTab } = await import("./shelfTabs");
  const { openProjectPage, projectMenu } = await import("./menuProbe");

  if (!screen.queryByLabelText("Rail", { selector: '[role="tree"]' })) openProjectPage("view:workstreams", projectMenu.path);
  await screen.findByLabelText("Rail", { selector: '[role="tree"]' });

  showShelfTab(tab);

  const panel = await waitFor(() => {
    const panel = document.querySelector(`.shelf .${tab.toLowerCase()}-tab`);

    if (!panel?.querySelector("[data-shelf-group], [data-fold], .todo-row, .empty-state, .pads-search")) throw new Error("Shelf list has not loaded");

    return panel;
  });

  if (tab === "Pads") await showPadsSearch();

  for (const fold of panel.querySelectorAll<HTMLElement>("[data-fold]")) {
    if (fold.getAttribute("aria-expanded") !== "false") continue;
    fireEvent.click(fold);
    await waitFor(() => {
      if (fold.getAttribute("aria-expanded") !== "true") throw new Error("Shelf fold has not opened");
    });
  }

  for (const control of panel.querySelectorAll<HTMLElement>('[data-shelf-group] .shelf-group-control')) {
    if (control.closest('[role="treeitem"]')?.getAttribute("aria-expanded") !== "false") continue;
    fireEvent.click(control);
    await waitFor(() => {
      if (control.closest('[role="treeitem"]')?.getAttribute("aria-expanded") !== "true") throw new Error("Shelf owner has not opened");
    });
  }
};

export const openFoldedRail = async (): Promise<void> => {
  const { fireEvent, waitFor } = await import("@solidjs/testing-library");
  const folded = () => [...document.querySelectorAll<HTMLElement>('.rail-tree button:is([aria-label="Expand"], .rail-chevron)[aria-expanded="false"]')];

  for (let pass = 0; pass < 8 && folded().length > 0; pass += 1) {
    const clicked = folded();

    for (const control of clicked) fireEvent.click(control);
    await waitFor(() => { if (clicked.some(control => control.isConnected && control.getAttribute("aria-expanded") === "false")) throw new Error("Rail folds have not opened"); });
  }
};
