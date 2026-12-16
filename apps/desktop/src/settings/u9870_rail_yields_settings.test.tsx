import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { RequestedApp as App } from "../testing/requestedApp";
import { seedApp } from "../testing/seeds";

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
