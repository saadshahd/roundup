import { cleanup, fireEvent, render, screen, within } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import { AskBar } from "../ask/AskBar";
import { ConnectedProjectContext } from "../state/connectedProject";
import { agent, door, event, NOW } from "../testing/nodes";
import { ToastHost } from "../testing/toastHost";
import { mountTodos } from "../todos/testHarness";

afterEach(() => { cleanup(); vi.useRealTimers(); });

const mount = async (nodes: RailNode[]) => {
  const m = await mountTodos([], true, structuredClone(nodes));
  render(() => <ToastHost><ConnectedProjectContext value={m.connected}><AskBar /></ConnectedProjectContext></ToastHost>);
  m.connected.showView(null);
  m.connected.showView("attention");
  await screen.findByRole("region", { name: "Needs you" });

  return m;
};

const panel = () => document.querySelector<HTMLElement>(".inbox") ?? document.body;

const rows = (scope: ParentNode) => [...scope.querySelectorAll("[data-row]")].map(each => each.getAttribute("data-row"));

const WORK: RailNode[] = [
  door("w", "working", "building", { name: "Mappleton", order: 0 }),
  agent("a", "needs-you", "Apply the comment on the header?", { name: "alpha", order: 1, parent: "w" }),
  agent("b", "needs-you", "Apply the comment on the footer?", { name: "beta", order: 2, parent: "w" }),
  agent("c", "needs-you", "Which branch?", { name: "gamma", order: 3 }),
];

it("oap11_two_asks_of_one_workstream_show_as_one_entry_naming_both", async () => {
  await mount(WORK);
  const rolled = within(panel()).getByRole("group", { name: "Mappleton" });
  expect(rows(rolled)).toEqual(["a:a", "a:b"]);
  expect(panel().querySelectorAll("[data-rollup]")).toHaveLength(1);
  expect(within(rolled).queryByRole("textbox")).toBeNull();
});

it("oap11_one_ask_is_its_own_entry", async () => {
  const m = await mount(WORK);
  const own = panel().querySelector<HTMLElement>('[data-agent="c"]') ?? document.body;
  expect(own.closest("[data-rollup]")).toBeNull();
  expect(rows(panel().querySelector("[data-rollup]") ?? document.body)).not.toContain("a:c");
  fireEvent.click(within(own).getByRole("button", { name: "Open" }));
  expect(m.connected.rail.selected()).toBe("c");
});

it("oap11_an_answered_ask_leaves_the_entry_and_the_others_stay", async () => {
  const m = await mount(WORK);
  m.app.emit(event({ name: "agent.status", data: { status_revision: "9", attempt: "1", id: "a", status: { kind: "working", label: "x", since: NOW + 1, finished: "0" } } }));
  await m.connected.rail.settled();
  await Promise.resolve();
  flush();
  expect(panel().querySelector("[data-rollup]")).toBeNull();
  expect(rows(panel())).toEqual(["a:b", "a:c"]);
});
