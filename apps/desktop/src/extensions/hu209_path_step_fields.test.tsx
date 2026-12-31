import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import type { CurrentPanel } from "@contracts/extension/CurrentPanel";
import type { Element } from "@contracts/extension/Element";
import type { PathStep } from "@contracts/extension_board/PathStep";
import { mountCentre } from "../testing/centreFixture";

afterEach(cleanup);

const rail: RailNode = { id: "ext:/hum", name: "hum", parent: null, order: 0, kind: "extension", state: "running", health: null, panel: true };

const step = (name: string, why: string, button: string): PathStep => ({ name, id: name.toLowerCase(), mark: "added", show: "always", open: true, children: [why, button] });

const elements = {
  root: { kind: "stack", children: ["a", "b"] },
  a: { kind: "path", steps: [step("Review", "whyA", "keepA")] },
  b: { kind: "path", steps: [step("Build", "whyB", "keepB")] },
  whyA: { kind: "input", label: "Why A", name: "why" },
  whyB: { kind: "input", label: "Why B", name: "why", value: "kept" },
  keepA: { kind: "button", label: "Skip A", action: { name: "skip", args: {} } },
  keepB: { kind: "button", label: "Skip B", action: { name: "skip", args: {} } },
} satisfies Record<string, Element>;

const shown: CurrentPanel = { dir: "/hum", render: "r1", panel: { root: "root", elements } };

const mount = () => mountCentre([rail], { select: rail.id, prepare: app => {
  app.handlers["panel.read"] = () => shown;
  app.handlers["panel.click"] = () => null;
} });

const clicks = (app: Awaited<ReturnType<typeof mount>>["app"]) => app.calls.filter(call => call.method === "panel.click");

it("hu209_hu210_a_field_in_a_path_step_reaches_hum", async () => {
  const { app } = await mount();
  const field = await screen.findByLabelText<HTMLInputElement>("Why A");

  fireEvent.input(field, { target: { value: "Not needed" } });
  fireEvent.click(screen.getByRole("button", { name: "Skip A" }));
  await waitFor(() => expect(clicks(app)).toHaveLength(1));
  expect(clicks(app)[0]?.params).toMatchObject({ element: "keepA", inputs: { why: "Not needed" } });
});

it("hu210_the_skip_reason_is_asked_by_placeholder_inside_the_path", async () => {
  await mount();

  expect(await screen.findByPlaceholderText("Why A")).toBe(await screen.findByLabelText("Why A"));
});

it("hu210_two_skip_asks_keep_their_own_reasons", async () => {
  const { app } = await mount();

  expect((await screen.findByLabelText<HTMLInputElement>("Why B")).value).toBe("kept");
  fireEvent.click(screen.getByRole("button", { name: "Skip B" }));
  await waitFor(() => expect(clicks(app)).toHaveLength(1));
  expect(clicks(app)[0]?.params).toMatchObject({ element: "keepB", inputs: { why: "kept" } });
});

it.each([["Move up", "keepA"], ["Move down", "keepB"]])("hu209_the_arrow_button_is_named_%s", async (name, element) => {
  const arrows: CurrentPanel = { ...shown, panel: { root: "root", elements: { ...elements, keepA: { kind: "button", label: "↑", action: { name: "hum.move-up", args: {} } }, keepB: { kind: "button", label: "↓", action: { name: "hum.move-down", args: {} } } } } };

  const { app } = await mountCentre([rail], { select: rail.id, prepare: app => {
    app.handlers["panel.read"] = () => arrows;
    app.handlers["panel.click"] = () => null;
  } });

  fireEvent.click(await screen.findByRole("button", { name }));
  await waitFor(() => expect(clicks(app)[0]?.params).toMatchObject({ element }));
});
