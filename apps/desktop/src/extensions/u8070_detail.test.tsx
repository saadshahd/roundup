import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import type { CurrentPanel } from "@contracts/extension/CurrentPanel";
import { mountCentre } from "../testing/centreFixture";

afterEach(cleanup);

const extension = (state: "running" | "stopped" = "running"): RailNode =>
  ({ id: "ext:/hum", name: "hum", parent: null, order: 0, kind: "extension", state, health: null, panel: true });

const shown = (render: string): CurrentPanel => ({
  dir: "/hum", render,
  panel: { root: "root", elements: {
    root: { kind: "stack", children: ["a", "b"] },
    a: { kind: "wait-row", icon: "scan-eye", title: "a", children: ["head", "fact", "actions", "error", "history"] },
    b: { kind: "wait-row", icon: "file", title: "b", children: [] },
    head: { kind: "decision-head", question: "Merge it?", reason: "CI is green" },
    fact: { kind: "fact-row", icon: "list-checks", label: "Checks", glyph: "pass", value: "12 passed", mono: false },
    actions: { kind: "action-bar", default: "approve", children: ["approve", "note", "ask"] },
    approve: { kind: "button", label: "Approve", action: { name: "approve", args: {} } },
    note: { kind: "button", label: "Rerun", action: { name: "rerun", args: {} }, icon: "rotate-ccw" },
    ask: { kind: "button", label: "Write a note", action: { name: "ask", args: {} }, icon: "square-pen" },
    error: { kind: "error-excerpt", first: "boom", hidden: 2, full: "boom\nline two\nline three" },
    history: { kind: "history-fold", summary: "Runs", outcomes: ["pass", "fail", "pass", "pass"], recent: ["run 4", "run 3", "run 2"], earlier: 1 },
  } },
});

const mount = (node: RailNode, current: () => CurrentPanel) => mountCentre([node], { select: node.id, prepare: app => { app.handlers["panel.read"] = current; app.handlers["panel.click"] = () => null; } });

const panel = (): HTMLElement => {
  const found = document.querySelector<HTMLElement>(".extension-panel");

  if (!found) throw new Error("no panel");

  return found;
};

const clicks = (app: { calls: { method: string }[] }) => app.calls.filter(call => call.method === "panel.click");

const enter = () => fireEvent.keyDown(panel(), { key: "Enter", code: "Enter" });

it("u8070_enter_with_the_panel_focused_sends_one_click_with_the_default_element", async () => {
  const { app } = await mount(extension(), () => shown("r1"));

  await screen.findByText("Merge it?");
  panel().focus();
  await waitFor(() => expect(panel().hasAttribute("data-focused")).toBe(true));
  enter();
  await waitFor(() => expect(clicks(app)).toHaveLength(1));
  expect(clicks(app)[0]).toMatchObject({ params: { render: "r1", element: "approve", inputs: {} } });
});

it("u8070_a_second_enter_before_the_next_render_sends_nothing", async () => {
  const { app } = await mount(extension(), () => shown("r1"));

  await screen.findByText("Merge it?");
  panel().focus();
  enter();
  await waitFor(() => expect(clicks(app)).toHaveLength(1));
  enter();
  fireEvent.click(screen.getByRole("button", { name: "Approve" }));
  expect(clicks(app)).toHaveLength(1);
});

it("u8070_enter_and_the_button_send_nothing_unfocused_down_or_after_a_click", async () => {
  const unfocused = await mount(extension(), () => shown("r1"));

  await screen.findByText("Merge it?");

  if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  fireEvent.keyDown(document.body, { key: "Enter", code: "Enter" });
  expect(clicks(unfocused.app)).toHaveLength(0);
  cleanup();

  const down = await mount(extension("stopped"), () => shown("r1"));

  await screen.findByText("Merge it?");
  panel().focus();
  enter();
  fireEvent.click(screen.getByRole("button", { name: "Approve" }));
  expect(clicks(down.app)).toHaveLength(0);
});

it("u8070_a_quiet_icon_button_has_an_accessible_name", async () => {
  const { app } = await mount(extension(), () => shown("r1"));

  const rerun = await screen.findByRole("button", { name: "Rerun" });

  expect(rerun.getAttribute("data-button")).toBe("icon");
  expect(screen.getAllByRole("button").filter(button => button.getAttribute("data-button") === "primary")).toHaveLength(1);
  fireEvent.click(screen.getByRole("button", { name: "Write a note" }));
  expect(clicks(app)).toHaveLength(0);
});

it("u8070_the_error_fold_and_the_history_fold_open_and_close", async () => {
  await mount(extension(), () => shown("r1"));

  for (const [label, hidden] of [["2 more lines · 24 characters", "line two"], ["Runs", "run 4"]] as const) {
    const trigger = await screen.findByText(label);

    expect(screen.queryByText(new RegExp(hidden, "u"))).toBeNull();
    fireEvent.click(trigger);
    await waitFor(() => expect(screen.getAllByText(new RegExp(hidden, "u")).length).toBeGreaterThan(0));
    fireEvent.click(trigger);
    await waitFor(() => expect(screen.queryByText(new RegExp(hidden, "u"))).toBeNull());
  }
});

it("ep34_the_default_button_carries_no_key_cap", async () => {
  await mount(extension(), () => shown("r1"));

  await screen.findByText("Merge it?");
  expect(panel().getElementsByClassName("key-chip")).toHaveLength(0);
  panel().focus();
  await waitFor(() => expect(panel().matches(":focus")).toBe(true));
  expect(panel().getElementsByClassName("key-chip")).toHaveLength(0);
});

it("ep34_icon_acts_draw_no_button", async () => {
  const current = shown("r1");
  const elements = current.panel?.elements ?? {};
  elements.actions = { kind: "action-bar", default: "", children: ["note", "ask"] };
  await mount(extension(), () => current);

  for (const name of ["Rerun", "Write a note"]) expect((await screen.findByRole("button", { name })).getAttribute("data-button")).toBe("icon");

  expect(screen.getAllByRole("button").filter(button => button.getAttribute("data-button") === "primary")).toHaveLength(0);
});

it("hu7_an_answer_button_calls_todo_answer_and_no_click", async () => {
  const current = shown("r1");
  const elements = current.panel?.elements ?? {};
  const answer = { kind: "button" as const, label: "Second", action: { name: "answer", args: {}, answer: { todo: 7, choice: "second" } } };
  elements.answer = answer;
  elements.actions = { kind: "action-bar", default: "approve", children: ["approve", "answer"] };
  const { app } = await mount(extension(), () => current);

  // SAFETY: the panel reads nothing from the reply.
  app.handlers["todo.answer"] = () => ({} as never);
  fireEvent.click(await screen.findByRole("button", { name: "Second" }));
  await waitFor(() => expect(app.calls.filter(call => call.method === "todo.answer")).toHaveLength(1));
  expect(app.calls.find(call => call.method === "todo.answer")?.params).toEqual({ id: 7, choice: "second" });
  expect(clicks(app)).toHaveLength(0);
});
