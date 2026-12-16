import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, expect, it } from "vitest";
import { RequestedApp as App } from "../testing/requestedApp";
import { seedApp } from "../testing/seeds";
import { STACK_BASE, surfaceRank, topSurface } from "../state/surfaceStack";

afterEach(() => { cleanup(); localStorage.clear(); });

const nodeRows = () => screen.getAllByRole("treeitem").filter(row => !row.id.includes("item-section:"));

const railRow = (index: number) => {
  const found = nodeRows()[index];

  if (!found) throw new Error("no row");

  return found;
};

const open = async (before?: (rows: HTMLElement[]) => void) => {
  render(() => <App app={seedApp("agents-10", Date.now()).app} initialShelfOpen={false} reducedMotion={() => true} clock={Date.now} />);
  const rows = await screen.findAllByRole("treeitem");
  before?.(rows);
  fireEvent.keyDown(window, { key: ",", code: "Comma", metaKey: true });
  await screen.findByRole("region", { name: "Settings" });

  return rows;
};

const yielded = async () => {
  await waitFor(() => expect(document.querySelector("[data-surface=settings]")).toBeNull());
  const content = document.querySelector<HTMLElement>(".settings-center-content");

  if (!content) throw new Error("no centre content");

  expect(content.inert).toBe(false);
  expect(content.style.visibility).not.toBe("hidden");
};

it("u9870e_a_rail_move_yields_settings_by_click", async () => {
  await open();
  fireEvent.click(railRow(1));
  await yielded();
});

it("u9870e_a_rail_move_yields_settings_by_arrow", async () => {
  await open(() => fireEvent.click(railRow(0)));
  const row = railRow(0);
  row.focus();
  fireEvent.keyDown(row, { key: "ArrowDown", code: "ArrowDown" });
  await yielded();
});

it("u9870f_settings_has_its_own_surface_and_the_centre_carries_its_rank", async () => {
  await open();
  flush();
  const centre = document.querySelector<HTMLElement>("[data-layout-panel=centre]");

  if (!centre) throw new Error("no centre");

  const view = screen.getByRole("region", { name: "Settings" });

  fireEvent.pointerDown(view);
  flush();
  expect(topSurface()).toBe("settings");
  expect(Number(centre.style.zIndex)).toBe(STACK_BASE + surfaceRank("settings"));
  fireEvent.pointerDown(centre);
  flush();
  expect(topSurface()).toBe("centre");
  expect(Number(centre.style.zIndex)).toBe(STACK_BASE + surfaceRank("centre"));
  fireEvent.pointerDown(view);
  flush();
  expect(topSurface()).toBe("settings");
});
