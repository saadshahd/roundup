import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import { agent } from "../testing/nodes";
import { mountTodos } from "../todos/testHarness";
import { AskBar } from "../ask/AskBar";
import { ConnectedProjectContext } from "../state/connectedProject";
import { ToastHost } from "../testing/toastHost";

afterEach(cleanup);

beforeEach(() => localStorage.clear());

const NODES: RailNode[] = [
  agent("a", "needs-you", "asks", { name: "alpha", order: 0 }),
  agent("b", "needs-you", "asks", { name: "beta", order: 1, snoozed_until: Date.now() + 3_600_000 }),
  agent("c", "needs-you", "asks", { name: "gamma", order: 2 }),
];

const mountInbox = async () => {
  const m = await mountTodos([], true, structuredClone(NODES));

  render(() => <ToastHost><ConnectedProjectContext value={m.connected}><AskBar /></ConnectedProjectContext></ToastHost>);
  m.connected.showView(null);
  m.connected.showView("attention");
  await screen.findByRole("region", { name: "Needs you" });

  return m;
};

const found = (root: ParentNode, selector: string): HTMLElement => {
  const each = root.querySelector<HTMLElement>(selector);

  if (!each) throw new Error(`missing ${selector}`);

  return each;
};

const panel = () => found(document, ".inbox");

const order = () => [...panel().querySelectorAll("[data-row]")].map(each => (each.getAttribute("data-row") ?? "").slice(2));

it("nsz4_the_inbox_lists_a_snoozed_ask_last_under_a_heading_with_no_number", async () => {
  const m = await mountInbox();

  expect(order()).toEqual(["a", "c", "b"]);

  const group = found(panel(), "[data-snoozed]");

  expect(group.querySelectorAll("[data-row]")).toHaveLength(1);
  expect(group.querySelector(".inbox-count")).toBeNull();

  m.app.handlers["agent.unsnooze"] = () => agent("b", "needs-you", "asks", { name: "beta" });
  fireEvent.click(within(group).getByRole("button", { name: "Unsnooze" }));
  await waitFor(() => expect(m.app.calls.filter(call => call.method === "agent.unsnooze").map(call => call.params)).toEqual([{ id: "b" }]));
});

it("nsz4_opening_a_snoozed_ask_shows_its_terminal", async () => {
  const m = await mountInbox();
  const group = found(panel(), "[data-snoozed]");

  fireEvent.click(within(group).getByRole("button", { name: "Open" }));
  expect(m.connected.rail.selected()).toBe("b");
});

it("nsz1_a_counted_row_offers_snooze_and_opens_the_picker", async () => {
  await mountInbox();

  fireEvent.click(within(found(panel(), '[data-row="a:a"]')).getByRole("button", { name: "Snooze" }));
  await screen.findByRole("dialog", { name: "Snooze" });
});
