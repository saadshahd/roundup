import { copy } from "../copy";
import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { agent, door, workstream } from "../../testing/nodes";
import { exitedTerminal, mountRail, railCallsTo, rowOf } from "../railFixture";

afterEach(cleanup);

const open = (name: string) => fireEvent.contextMenu(rowOf(name), { clientX: 120, clientY: 80 });

const exited = (id: string, over = {}) => agent(id, "done", "stopped", { can_resume: true, has_conversation: true, can_pick_up: true, ...over });

it("pu7_pick_up_shows_for_an_exited_agent_below_resume", async () => {
  const { app } = await mountRail([exited("a")], [exitedTerminal("a", 0)]);

  open("a");
  const labels = app.menuLabels();

  expect(labels).toContain(copy.pickUpFromNote);
  expect(labels.indexOf(copy.resume)).toBeLessThan(labels.indexOf(copy.pickUpFromNote));
});

it("pu7_a_live_agent_has_no_pick_up", async () => {
  const { app } = await mountRail([agent("a", "idle", "ready", { has_conversation: true })]);

  open("a");

  expect(app.menuLabels()).not.toContain(copy.pickUpFromNote);
});

it("pu7_a_workstream_offers_call_it_a_day_and_pick_up_by_what_is_under_it", async () => {
  const { app } = await mountRail([door("w", "idle", "ready"), agent("l", "idle", "ready", { parent: "w", can_call_it_a_day: true })]);

  open("w");
  expect(app.menuLabels()).toContain(copy.callItADayFor(1));
  expect(app.menuLabels()).not.toContain(copy.pickUpStopped(1));
  cleanup();

  const both = await mountRail([door("w", "idle", "ready"), exited("x", { parent: "w" })], [exitedTerminal("x", 0)]);

  open("w");
  expect(both.app.menuLabels()).toContain(copy.pickUpStopped(1));
  expect(both.app.menuLabels()).not.toContain(copy.callItADayFor(1));
});

it("pu7_choosing_an_item_sends_one_call", async () => {
  const { app } = await mountRail([door("w", "idle", "ready"), agent("l", "idle", "ready", { parent: "w", can_call_it_a_day: true }), exited("x", { parent: "w" })], [exitedTerminal("x", 0)]);
  app.handlers["agent.callItADay"] = () => ({ asked: ["l"], kept: [] });
  app.handlers["agent.pickUp"] = () => ({ started: [], failed: [] });

  open("w");
  await app.pickMenu(copy.callItADayFor(1));
  await waitFor(() => expect(railCallsTo(app, "agent.callItADay")).toEqual([{ scope: "w" }]));
  open("w");
  await app.pickMenu(copy.pickUpStopped(1));
  await waitFor(() => expect(railCallsTo(app, "agent.pickUp")).toEqual([{ id: null, scope: "w", engine: null }]));
  expect(railCallsTo(app, "agent.prompt")).toEqual([]);
});
