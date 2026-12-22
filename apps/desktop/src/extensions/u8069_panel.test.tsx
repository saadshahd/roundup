import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import type { CurrentPanel } from "@contracts/extension/CurrentPanel";
import type { Element } from "@contracts/extension/Element";
import { mountCentre } from "../testing/centreFixture";
import { event } from "../testing/nodes";

afterEach(cleanup);

const extension = (state: "running" | "stopped" = "running", health: string | null = null): RailNode =>
  ({ id: "ext:/hum", name: "hum", parent: null, order: 0, kind: "extension", state, health, panel: true });

const text = (line: string): Element => ({ kind: "text", text: line });

const shown = (render: string, more = false): CurrentPanel => ({
  dir: "/hum", render,
  panel: { root: "root", elements: {
    root: { kind: "stack", children: ["title", "a", "b", ...(more ? ["c"] : []), "go"] },
    title: { kind: "heading", text: "hum" },
    a: { kind: "wait-row", icon: "scan-eye", title: "a", children: ["a1"] },
    b: { kind: "wait-row", icon: "file-diff", title: "b", children: ["b1", "b2"] },
    c: { kind: "wait-row", icon: "file", title: "c", children: [] },
    a1: text("a1"), b1: text("b1"), b2: text("b2"),
    go: { kind: "button", label: "go", action: { name: "approve", args: {} } },
  } },
});

const mount = (node: RailNode, current: () => CurrentPanel) => mountCentre([node], { select: node.id, prepare: app => { app.handlers["panel.read"] = current; app.handlers["panel.click"] = () => null; } });

const panel = (): HTMLElement => {
  const found = document.querySelector<HTMLElement>(".extension-panel");

  if (!found) throw new Error("no panel");

  return found;
};

const waits = () => screen.getAllByRole("option");

const chosenAt = () => waits().findIndex(wait => wait.getAttribute("aria-selected") === "true");

const detailLines = () => panel().querySelectorAll(".panel-detail p").length;

it("u8069_selecting_the_node_draws_the_panel_and_panel_changed_redraws_it", async () => {
  let current = shown("r1");
  const { app, connected } = await mount(extension(), () => current);

  await waitFor(() => expect(waits()).toHaveLength(2));
  expect(detailLines()).toBe(1);

  current = shown("r2", true);
  app.emit(event({ name: "panel.changed", data: { dir: "/hum", render: "r2" } }));
  await waitFor(() => expect(waits()).toHaveLength(3));
  expect(connected.panels.current("/hum")?.render).toBe("r2");
});

it("u8069_arrow_keys_move_the_chosen_wait_and_call_nothing", async () => {
  const { app } = await mount(extension(), () => shown("r1"));

  await waitFor(() => expect(chosenAt()).toBe(0));
  panel().focus();
  const before = app.calls.length;

  fireEvent.keyDown(panel(), { key: "ArrowDown", code: "ArrowDown" });
  await waitFor(() => expect(chosenAt()).toBe(1));
  expect(detailLines()).toBe(2);
  fireEvent.keyDown(panel(), { key: "ArrowUp", code: "ArrowUp" });
  await waitFor(() => expect(chosenAt()).toBe(0));
  expect(app.calls.length).toBe(before);
});

it("u8069_arrow_keys_do_nothing_while_the_panel_is_unfocused", async () => {
  await mount(extension(), () => shown("r1"));

  await waitFor(() => expect(chosenAt()).toBe(0));

  if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  fireEvent.keyDown(document.body, { key: "ArrowDown", code: "ArrowDown" });
  expect(chosenAt()).toBe(0);
});

it("u8069_a_down_node_keeps_the_last_panel_with_every_control_disabled_and_sends_no_click", async () => {
  const { app } = await mount(extension("stopped", "stopped"), () => shown("r1"));

  await waitFor(() => expect(waits()).toHaveLength(2));
  expect(panel().querySelector(".panel-health")).not.toBeNull();
  const button = screen.getByRole("button", { name: "go" });

  expect(button.getAttribute("aria-disabled")).toBe("true");
  fireEvent.click(button);
  panel().focus();
  fireEvent.keyDown(panel(), { key: "ArrowDown", code: "ArrowDown" });
  expect(chosenAt()).toBe(0);
  expect(app.calls.some(call => call.method === "panel.click")).toBe(false);
});

it("u8069_before_the_first_show_the_centre_says_so", async () => {
  await mount(extension(), () => ({ dir: "/hum", render: null, panel: null }));

  await waitFor(() => expect(panel().querySelectorAll("p")).toHaveLength(1));
  expect(screen.queryAllByRole("option")).toHaveLength(0);
});
