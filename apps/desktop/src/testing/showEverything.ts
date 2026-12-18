import type { RailNode } from "@contracts/agent/RailNode";
import type { ConnectedProject } from "../state/connectedProject";
import { SCOPE_ROW, workstream } from "./nodes";

/** A spare Workstream lets selection-lifetime tests reach nothing selected. */
export const withScopeRow = (nodes: readonly RailNode[]): RailNode[] => [...nodes, workstream(SCOPE_ROW, { name: "scope", order: 999 })];

/** U2744a: read the entire Project with nothing selected. */
export const showEverything = async (connected: ConnectedProject): Promise<void> => {
  await connected.rail.settled();
  connected.rail.select(null);
};

/** Open Unassigned in a rendered App whose Rail selects nothing (U6244b). */
export const showEverythingInApp = async (_name = /backend/, tab: "Todos" | "Pads" = "Todos"): Promise<void> => {
  const { fireEvent, screen, waitFor } = await import("@solidjs/testing-library");
  const { showPadsSearch, showShelfTab } = await import("./shelfTabs");
  const { openProjectPage, projectMenu } = await import("./menuProbe");

  if (!screen.queryByLabelText("Rail", { selector: '[role="tree"]' })) openProjectPage("view:workstreams", projectMenu.path);
  await screen.findByLabelText("Rail", { selector: '[role="tree"]' });

  showShelfTab(tab);

  const panel = await waitFor(() => {
    const panel = document.querySelector(`.shelf .${tab.toLowerCase()}-tab`);

    if (!panel?.querySelector("[data-shelf-group], .shelf-done-line, .empty-state, .pads-count-line")) throw new Error("Shelf list has not loaded");

    return panel;
  });

  if (tab === "Pads") await showPadsSearch();

  for (const control of panel.querySelectorAll<HTMLElement>('[data-shelf-group] .shelf-group-control')) {
    if (control.closest('[role="treeitem"]')?.getAttribute("aria-expanded") !== "false") continue;
    fireEvent.click(control);
    await waitFor(() => {
      if (control.closest('[role="treeitem"]')?.getAttribute("aria-expanded") !== "true") throw new Error("Shelf owner has not opened");
    });
  }
};

/** RF1 folds the quiet Workstreams of a rendered Rail by itself; this opens them all, for a test of the rows beneath them. */
export const openFoldedRail = async (): Promise<void> => {
  const { fireEvent, waitFor } = await import("@solidjs/testing-library");
  const folded = () => [...document.querySelectorAll<HTMLElement>('.rail-tree button[aria-label="Expand"][aria-expanded="false"]')];

  for (let pass = 0; pass < 8 && folded().length > 0; pass += 1) {
    const before = folded().length;

    for (const control of folded()) fireEvent.click(control);
    await waitFor(() => { if (folded().length >= before) throw new Error("Rail folds have not opened"); });
  }
};
