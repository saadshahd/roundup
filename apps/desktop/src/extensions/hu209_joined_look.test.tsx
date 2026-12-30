import { cleanup, fireEvent, screen, within } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import type { CurrentPanel } from "@contracts/extension/CurrentPanel";
import type { PanelClick } from "@contracts/extension/PanelClick";
import type { Element } from "@contracts/extension/Element";
import { mountCentre } from "../testing/centreFixture";
import { agent } from "../testing/nodes";

afterEach(cleanup);

let seen = 0;

let dir = "/hu209-0";

let extension: RailNode;

let joined = true;

const clicks = vi.fn();

beforeEach(() => {
  seen += 1;
  joined = true;
  clicks.mockClear();
  dir = `/hu209-${seen}`;
  extension = { id: `ext:${dir}`, name: "hum", parent: null, order: 0, kind: "extension", state: "running", health: null, panel: true };
});

const elements = () => {
  const path: Element = { kind: "path", steps: [
    { mark: "done", name: "Ask", at: { kind: "label", text: "You" } },
    { mark: "next", name: "Review", at: { kind: "label", text: "Reviewer" }, note: "Skipped when tiny", button: { label: "Skip", action: { name: "skip", args: {} } } },
    { mark: "added", name: "Lint" },
  ] };

  if (path.kind === "path" && joined) path.joined = true;

  return {
    root: { kind: "stack", children: ["row", "plain", "path"] },
    row: { kind: "button", label: "Change", action: { name: "pick", args: {} }, row: { note: "Done when: merged", side: "Not saved", selected: true } },
    plain: { kind: "button", label: "Plain", action: { name: "plain", args: {} } },
    path,
  } satisfies Record<string, Element>;
};

const shown = (): CurrentPanel => ({ dir, render: "r1", panel: { root: "root", elements: elements() } });

const mount = () => mountCentre([extension, agent("a1", "idle", "", { parent: null })], { select: extension.id, prepare: app => {
  app.handlers["panel.read"] = () => shown();
  app.handlers["panel.click"] = (params: PanelClick) => (clicks(params.element), null);
} });

it("hu209_a_joined_path_still_runs_a_step_button_once", async () => {
  await mount();

  expect(within(await screen.findByRole("list", { name: "Progress" })).getAllByRole("listitem")).toHaveLength(3);
  fireEvent.click(screen.getByRole("button", { name: "Skip" }));
  expect(clicks).toHaveBeenCalledTimes(1);
});

it("hu216_a_path_without_joined_draws_the_same_steps", async () => {
  joined = false;
  await mount();

  expect(within(await screen.findByRole("list", { name: "Progress" })).getAllByRole("listitem")).toHaveLength(3);
});

it("hu209_a_row_button_is_pressed_when_selected_and_runs_its_action_once", async () => {
  await mount();

  const row = await screen.findByRole("button", { name: /Change/ });

  expect(row.getAttribute("aria-pressed")).toBe("true");
  fireEvent.click(row);
  expect(clicks).toHaveBeenCalledWith("row");
  expect(screen.getByRole("button", { name: "Plain" }).hasAttribute("aria-pressed")).toBe(false);
});
