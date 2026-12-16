import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { agent, door, node, workstream } from "../testing/nodes";
import { createFakeApp } from "../testing/fakeApp";
import { ForkSheet } from "../fork/ForkSheet";
import { mountRail } from "../rail/railFixture";
import { mountTodos, todo } from "../todos/testHarness";
import { foldMotion } from "./fold";
import type { FoldEngine } from "./fold";

const engine = { animateLayout: vi.fn<FoldEngine["animateLayout"]>(), animate: vi.fn<FoldEngine["animate"]>() };

let stop = () => {};

beforeEach(() => {
  engine.animateLayout.mockReset().mockImplementation((_scope, update) => update().then(() => ({ finished: new Promise<void>(() => {}) })));
  engine.animate.mockReset();
  stop = foldMotion(document, () => false, engine);
});

afterEach(() => { stop(); cleanup(); localStorage.clear(); });

it("u6398a_a_pointer_press_on_the_rail_section_head_and_workstream_chevron_starts_one_projection_each", async () => {
  await mountRail([node("root", { order: 0 }), workstream("mode", { order: 1 }), node("mode-child", { parent: "mode" })]);

  for (const selector of [".rail-chevron", ".rail-tree .section-head"]) {
    engine.animateLayout.mockClear();
    fireEvent.click(document.querySelector(selector)!, { detail: 1 });
    expect(engine.animateLayout).toHaveBeenCalledOnce();
  }
});

it("u6398a_a_pointer_press_on_the_todos_done_fold_starts_one_projection", async () => {
  await mountTodos([todo(1, { done: true, title: "old one" }), todo(2)]);
  fireEvent.click(await screen.findByRole("button", { name: "1 done" }), { detail: 1 });
  expect(engine.animateLayout).toHaveBeenCalledOnce();
  expect(screen.getByText(/old one/)).toBeTruthy();
});

it("u6398a_the_todos_done_fold_fades_its_leaving_rows_out_through_opacity", async () => {
  await mountTodos([todo(1, { done: true, title: "old one" }), todo(2)]);
  const toggle = await screen.findByRole("button", { name: "1 done" });
  fireEvent.click(toggle, { detail: 1 });
  engine.animate.mockClear();
  fireEvent.click(toggle, { detail: 1 });
  await waitFor(() => expect(engine.animate).toHaveBeenCalledWith(expect.any(Element), { opacity: [1, 0] }, expect.anything()));
  const leaving = engine.animate.mock.calls.map(call => call[0]).find(element => element.hasAttribute("inert"));
  expect(leaving?.isConnected).toBe(true);
});

it("u6398a_a_pointer_press_on_the_idle_fold_starts_one_projection", async () => {
  await mountRail([workstream("stream"), agent("parent", "done", "done", { parent: "stream", final_text: { attempt: "1", turn: "1", finished: "0", kind: "empty" } })]);
  await waitFor(() => expect(document.querySelector('.rail-fold:not([data-id^="board:"])')).not.toBeNull());
  fireEvent.click(document.querySelector('.rail-fold:not([data-id^="board:"])')!, { detail: 1 });
  expect(engine.animateLayout).toHaveBeenCalledOnce();
});

it("u6398a_a_pointer_press_on_a_shelf_owner_group_starts_one_projection", async () => {
  await mountTodos([todo(1), todo(2)]);
  const control = await waitFor(() => document.querySelector<HTMLElement>(".shelf-group-control")!);
  fireEvent.click(control, { detail: 1 });
  expect(engine.animateLayout).toHaveBeenCalledOnce();
});

it("u6398a_a_pointer_press_on_the_rail_footer_list_starts_one_projection", async () => {
  const { connected } = await mountRail([agent("a", "working", "busy", { alert_level: "quiet" })]);
  connected.held.retain({ agent: "a", name: "Agent", kind: "needs-you", line: "needs you", at: 1 });

  const trigger = await waitFor(() => {
    const found = document.querySelector<HTMLElement>(".rail-footer .disclosure-trigger");
    expect(found).not.toBeNull();

    return found!;
  });

  fireEvent.click(trigger, { detail: 1 });
  expect(engine.animateLayout).toHaveBeenCalledOnce();
});

it("u6398a_a_pointer_press_on_a_fork_sheet_branch_starts_one_projection", async () => {
  const nodes = [door("d", "working", "Door", { name: "Door", order: 0 }), agent("a", "working", "busy", { name: "Agent", parent: "d", order: 0 })];
  render(() => <ForkSheet app={createFakeApp()} open sources={() => [{ path: "/p", name: "p", nodes }]} onClose={() => {}} />);
  const sheet = await screen.findByRole("dialog");
  fireEvent.click(sheet.querySelector<HTMLElement>('[role="treeitem"][data-branch]')!, { detail: 1 });
  expect(engine.animateLayout).toHaveBeenCalledOnce();
});
