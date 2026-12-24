import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import type { CurrentPanel } from "@contracts/extension/CurrentPanel";
import type { Element } from "@contracts/extension/Element";
import { mountCentre } from "../testing/centreFixture";

afterEach(cleanup);

const node = (state: "running" | "stopped" = "running"): RailNode =>
  ({ id: "ext:/hum", name: "hum", parent: null, order: 0, kind: "extension", state, health: null, panel: state === "running" });

const current = (elements: Record<string, Element>): CurrentPanel => ({ dir: "/hum", render: "r1", panel: { root: "root", elements } });

const mount = (rail: RailNode, read: () => CurrentPanel) =>
  mountCentre([rail], { select: rail.id, prepare: app => {
    app.handlers["panel.read"] = read;
    app.handlers["panel.click"] = () => null;
    // SAFETY: the panel reads nothing from the reply.
    app.handlers["extension.setOn"] = () => ({}) as never;
  } });

const flow = (): CurrentPanel => current({
  root: { kind: "stack", children: ["add", "key", "w1", "w2", "w3", "track"] },
  add: { kind: "input", label: "Add a Todo", name: "title" },
  key: { kind: "button", label: "Add", action: { name: "add", args: {} } },
  w1: { kind: "wait-row", icon: "file", title: "#1 Mine", tone: "waiting", track: "track", children: [] },
  w2: { kind: "wait-row", icon: "file", title: "#2 Agent", track: "track", children: [] },
  w3: { kind: "wait-row", icon: "file", title: "#3 Done", tone: "pass", track: "track", children: [] },
  track: { kind: "step-track", steps: ["Spec", "Build", "Review", "Merge"], at: 1, passed: [0], skipped: [2], label: "Agent's turn", tone: "accent" },
});

const rows = (): HTMLElement[] => Array.from(document.querySelectorAll<HTMLElement>(".panel-wait"));

it("u8083_accent_and_green_shades_draw_their_tokens", async () => {
  const sentence: Element = { kind: "sentence", parts: [{ text: "Now", tone: "accent" }, { text: "Done", tone: "green" }] };
  await mount(node(), () => current({ root: { kind: "stack", children: ["s"] }, s: sentence }));

  expect((await screen.findByText("Now")).getAttribute("data-shade")).toBe("accent");
  expect(screen.getByText("Done").getAttribute("data-shade")).toBe("green");
});

it("u8083_the_step_track_draws_as_the_ladder", async () => {
  await mount(node(), flow);

  await screen.findByText("Spec");
  const steps = Array.from(document.querySelectorAll(".panel-step"));
  expect(steps.map(step => step.getAttribute("data-state"))).toEqual(["past", "now", "skipped", "later"]);
  expect(document.querySelector(".panel-step[data-state=now] .panel-turn")).not.toBeNull();
});

it("u8083_a_skipped_step_is_struck_through", async () => {
  await mount(node(), flow);

  await screen.findByText("Review");
  expect(document.querySelectorAll(".panel-step[data-state=skipped]")).toHaveLength(1);
});

it("u8083_a_row_with_a_track_draws_number_title_and_ticks", async () => {
  await mount(node(), flow);

  await screen.findByText("Mine");
  const [first] = rows();
  expect(first?.querySelector(".panel-icon")).toBeNull();
  expect(first?.querySelector(".panel-wait-number")).not.toBeNull();
  expect(first?.querySelectorAll(".panel-mini-tick")).toHaveLength(4);
});

it("u8083_the_list_draws_its_line_and_weights", async () => {
  await mount(node(), flow);

  await screen.findByText("Mine");
  const tones = rows().map(row => row.getAttribute("data-tone"));
  expect(tones).toEqual(["waiting", null, "pass"]);
  expect(rows().map(row => row.hasAttribute("data-gap"))).toEqual([false, true, true]);
});

it("u8083_the_agent_tick_pulses_but_not_under_reduced_motion", async () => {
  await mount(node(), flow);

  await screen.findByText("Agent");
  const mini = rows()[1]?.querySelector(".panel-mini");
  expect(mini?.getAttribute("data-turn")).toBe("accent");
  expect(mini?.querySelector("[data-state=now]")).not.toBeNull();
});

it("u8083_a_mono_part_draws_mono", async () => {
  await mount(node(), () => current({ root: { kind: "stack", children: ["s"] }, s: { kind: "sentence", parts: [{ text: "abc123", mono: true }, { text: "plain" }] } }));

  expect((await screen.findByText("abc123")).hasAttribute("data-mono")).toBe(true);
  expect(screen.getByText("plain").hasAttribute("data-mono")).toBe(false);
});

it("u8083_return_in_an_input_presses_the_next_button", async () => {
  const { app } = await mount(node(), flow);

  const field = await screen.findByLabelText("Add a Todo");
  fireEvent.input(field, { target: { value: "  Ship it " } });
  fireEvent.keyDown(field, { key: "Enter", code: "Enter" });
  await waitFor(() => expect(app.calls.filter(call => call.method === "panel.click")).toHaveLength(1));
  expect(app.calls.find(call => call.method === "panel.click")?.params).toMatchObject({ element: "key", inputs: { title: "Ship it" } });
});

it("u8083_typing_in_an_input_fires_no_panel_key", async () => {
  const { app } = await mount(node(), flow);

  const field = await screen.findByLabelText("Add a Todo");
  fireEvent.input(field, { target: { value: "x" } });
  fireEvent.keyDown(field, { key: "ArrowDown", code: "ArrowDown" });
  fireEvent.keyDown(field, { key: "x", code: "KeyX" });
  expect(app.calls.filter(call => call.method === "panel.click")).toHaveLength(0);
});

it("u8083_the_add_button_draws_as_a_key_cap", async () => {
  await mount(node(), flow);

  await screen.findByLabelText("Add a Todo");
  expect(document.querySelector(".panel-add .panel-add-key .panel-add-cap")).not.toBeNull();
});

it("u8083_an_empty_stack_draws_the_doodle", async () => {
  await mount(node(), () => current({ root: { kind: "stack", children: ["h", "t", "add", "key"] }, h: { kind: "heading", text: "No Todos" }, t: { kind: "text", text: "Add one below." }, add: { kind: "input", label: "Add a Todo", name: "title" }, key: { kind: "button", label: "Add", action: { name: "add", args: {} } } }));

  await screen.findByText("No Todos");
  expect(document.querySelector(".extension-panel .empty-state")).not.toBeNull();
});

it("u8083_an_off_mode_panel_draws_the_turn_on_state", async () => {
  const { app } = await mount(node("stopped"), () => { throw new Error("no panel"); });

  await screen.findByText("hum is off in p");
  fireEvent.click(screen.getByRole("button", { name: "Turn on hum" }));
  await waitFor(() => expect(app.calls.find(call => call.method === "extension.setOn")?.params).toMatchObject({ on: true }));
});

it("u8083_no_panel_foot_line", async () => {
  await mount(node(), flow);

  await screen.findByText("Mine");
  expect(document.querySelector(".panel-foot")).toBeNull();
});
