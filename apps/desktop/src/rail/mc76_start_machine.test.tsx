import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { Machine } from "@contracts/machine/Machine";
import { workstream } from "../testing/nodes";
import { copy } from "./copy";
import { mountRail, railCallsTo } from "./railFixture";

afterEach(() => { cleanup(); localStorage.clear(); });

const groupWith = async (machines: Machine[]) => {
  const mounted = await mountRail([workstream("w")], [], undefined, undefined, { machines });
  await waitFor(() => expect(mounted.app.calls.some(call => call.method === "machine.list")).toBe(true));
  fireEvent.click(await screen.findByRole("button", { name: "Create" }));
  const menu = await screen.findByRole("menu");
  await waitFor(() => expect(within(menu).getAllByRole("menuitem").length).toBeGreaterThan(0));

  return { mounted, menu, group: within(menu).queryByRole("group", { name: copy.startMachine }) };
};

it("mc76_the_start_machine_field_needs_an_online_machine", async () => {
  expect((await groupWith([])).group).toBeNull();
  cleanup();
  expect((await groupWith([{ name: "dead", details: {}, reachable: false }])).group).toBeNull();
  cleanup();
  const { menu } = await groupWith([{ name: "box", details: {}, reachable: true }]);
  const group = within(menu).getByRole("group", { name: copy.startMachine });
  expect(within(group).getAllByRole("menuitemradio").map(item => item.textContent)).toEqual([copy.thisMac, "box"]);
});

it("mc76_a_picked_machine_does_not_outlive_its_start", async () => {
  const { mounted, menu } = await groupWith([{ name: "box", details: {}, reachable: true }]);
  mounted.app.handlers["agent.spawn"] = () => workstream("spawned");
  fireEvent.click(await within(menu).findByRole("menuitemradio", { name: "box" }));
  fireEvent.click(within(menu).getByRole("menuitem", { name: /^Agent/ }));
  await waitFor(() => expect(railCallsTo(mounted.app, "agent.spawn")).toHaveLength(1));
  fireEvent.keyDown(document, { key: "n", metaKey: true });
  await waitFor(() => expect(railCallsTo(mounted.app, "agent.spawn")).toHaveLength(2));
  const [first, second] = railCallsTo(mounted.app, "agent.spawn");
  expect(first).toMatchObject({ machine: "box" });
  expect(second).not.toHaveProperty("machine");
});
