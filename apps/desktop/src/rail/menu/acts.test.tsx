import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { copy } from "../copy";
import { agent, door } from "../../testing/nodes";
import { exitedTerminal, mountRail, rowOf } from "../railFixture";

afterEach(cleanup);

const open = (name: string) => fireEvent.contextMenu(rowOf(name), { clientX: 120, clientY: 80 });

const exited = (id: string, can_pick_up: boolean) => agent(id, "done", "stopped", { parent: "w", can_resume: true, has_conversation: true, can_pick_up });

const live = (id: string, can_call_it_a_day: boolean) => agent(id, can_call_it_a_day ? "idle" : "needs-you", "x", { parent: "w", can_call_it_a_day });

it("act1a_counts_only_who_it_asks", async () => {
  const { app } = await mountRail([door("w", "idle", "ready"), live("orchid", true), live("basil", false)]);
  open("w");
  expect(app.menuLabels()).toContain(copy.callItADayFor(1));
});

it("act1a_hides_the_call_when_no_one_is_asked", async () => {
  const { app } = await mountRail([door("w", "idle", "ready"), live("basil", false)]);
  open("w");
  expect(app.menuLabels().some(label => label.startsWith("Call it a day"))).toBe(false);
});

it("act1b_tells_how_many_were_asked", async () => {
  const { app } = await mountRail([door("w", "idle", "ready"), live("orchid", true), live("basil", true)]);
  app.handlers["agent.callItADay"] = () => ({ asked: ["orchid"], kept: [{ id: "basil", reason: "unreported" }] });
  open("w");
  await app.pickMenu(copy.callItADayFor(2));
  await waitFor(() => expect(document.body.textContent).toContain(copy.askTip(1)));
});

it("act1c_counts_only_who_it_starts", async () => {
  const { app } = await mountRail([door("w", "idle", "ready"), exited("orchid", true), exited("basil", false)], [exitedTerminal("orchid", 0), exitedTerminal("basil", 0)]);
  open("w");
  expect(app.menuLabels()).toContain(copy.pickUpStopped(1));
});

it("act1d_rail_shows_a_failed_pick_up", async () => {
  const { app } = await mountRail([door("w", "idle", "ready"), exited("orchid", true)], [exitedTerminal("orchid", 0)]);
  app.handlers["agent.pickUp"] = () => ({ started: [], failed: [{ id: "orchid", error: "the engine is not installed" }] });
  open("w");
  await app.pickMenu(copy.pickUpStopped(1));
  await screen.findByText(/orchid: the engine is not installed/);
});

it("act1e_no_switch_without_a_conversation", async () => {
  const { app } = await mountRail([agent("orchid", "idle", "ready", { has_conversation: false, can_switch_permissions: false })]);
  open("orchid");
  expect((app.shownMenus.at(-1)?.items ?? []).flatMap(item => [item.label, ...item.children?.map(child => child.label) ?? []])).not.toContain(copy.skipPermissions);
});

it("act1e_switch_offered_when_the_engine_store_holds_the_session", async () => {
  const { app } = await mountRail([agent("orchid", "working", "busy", { has_conversation: false, can_switch_permissions: true })]);
  open("orchid");
  expect((app.shownMenus.at(-1)?.items ?? []).flatMap(item => [item.label, ...item.children?.map(child => child.label) ?? []])).toContain(copy.skipPermissions);
});
