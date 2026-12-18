import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { workstream } from "../testing/nodes";
import { copy } from "./copy";
import { mountRail, railCallsTo } from "./railFixture";

afterEach(() => { cleanup(); localStorage.clear(); });

const openMenu = async () => {
  fireEvent.click(await screen.findByRole("button", { name: "Create" }));

  return screen.findByRole("menu");
};

const send = async (mounted: Awaited<ReturnType<typeof mountRail>>, choose?: string) => {
  mounted.app.handlers["agent.spawn"] = () => workstream("spawned");
  const menu = await openMenu();

  if (choose) fireEvent.click(await within(menu).findByRole("menuitemradio", { name: choose }));

  fireEvent.click(within(menu).getByRole("menuitem", { name: /^Agent/ }));
  await waitFor(() => expect(railCallsTo(mounted.app, "agent.spawn")).toHaveLength(1));

  return railCallsTo(mounted.app, "agent.spawn")[0];
};

it("mc34_override_starts_on_named_machine", async () => {
  const mounted = await mountRail([workstream("w")], [], undefined, undefined, { machines: [{ name: "box", details: {} }] });
  const call = await send(mounted, "box");
  expect(call).toMatchObject({ machine: "box" });
});

it("mc34_no_override_leaves_the_pick_to_the_door", async () => {
  const mounted = await mountRail([workstream("w")], [], undefined, undefined, { machines: [{ name: "box", details: {} }] });
  await waitFor(() => expect(mounted.app.calls.some(call => call.method === "machine.list")).toBe(true));
  const call = await send(mounted);
  expect(call).toEqual(expect.not.objectContaining({ machine: expect.anything() }));
});

it("mc34_no_machine_field_while_this_mac_is_the_only_machine", async () => {
  const mounted = await mountRail([workstream("w")]);
  await waitFor(() => expect(mounted.app.calls.some(call => call.method === "machine.list")).toBe(true));
  const menu = await openMenu();
  await waitFor(() => expect(within(menu).getAllByRole("menuitem").length).toBeGreaterThan(0));
  expect(within(menu).queryByRole("group", { name: copy.startMachine })).toBeNull();
});

it("mc34_no_dispatch_panel", async () => {
  const mounted = await mountRail([workstream("w")], [], undefined, undefined, { machines: [{ name: "box", details: {} }] });
  await waitFor(() => expect(mounted.app.calls.some(call => call.method === "machine.list")).toBe(true));

  for (const role of ["complementary", "region", "dialog", "tree", "tablist"] as const) {
    expect(screen.queryAllByRole(role, { name: /box/ })).toHaveLength(0);
  }
});
