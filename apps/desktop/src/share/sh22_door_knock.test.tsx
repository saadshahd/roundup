import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { itemOf, mountRail, railCallsTo, rowGlyph, rowNames } from "../rail/railFixture";
import { door, event } from "../testing/nodes";
import { knock, mountKnocking } from "./knockFixture";

afterEach(cleanup);

it("sh22_a_waiting_knock_is_the_doors_needs_you", async () => {
  const { app } = await mountKnocking(() => [knock()]);

  expect(rowGlyph("Audit").getAttribute("aria-label")).toMatch(/needs-you, @alex knocks/i);
  fireEvent.click(itemOf("Audit"));
  expect(await screen.findByRole("dialog")).toBeTruthy();
  expect(railCallsTo(app, "share.knocks")).toEqual([{ workstream: "ws" }]);
});

it("sh22_a_knock_raises_no_other_alert", async () => {
  const { app } = await mountKnocking(() => [knock()]);

  expect(rowNames()).toEqual(["Audit", "a"]);
  expect([...document.querySelectorAll("[role=alert], [role=status]")].map(each => each.textContent)).toEqual(expect.not.arrayContaining(["@alex knocks"]));
  expect(document.querySelector("[data-toast], [data-part=toast]")).toBeNull();
  expect(app.calls.filter(call => call.method.startsWith("share.") && call.method !== "share.knocks")).toEqual([]);
});

it("sh22_a_decided_knock_clears_the_door", async () => {
  const { app, rail } = await mountRail([door("ws", "idle", "idle", { name: "Audit" })], [], undefined, undefined, {}, [], undefined, app => { app.handlers["share.knocks"] = () => ({ knocks: [] }); });

  expect(rowGlyph("Audit").getAttribute("aria-label")).not.toMatch(/knocks/);
  fireEvent.click(itemOf("Audit"));
  await waitFor(() => expect(rail.selected()).toBe("ws"));
  expect(railCallsTo(app, "share.knocks")).toEqual([]);
  expect(screen.queryByRole("dialog")).toBeNull();
});

it("sh22_an_agents_needs_you_still_opens_its_terminal", async () => {
  const { app, rail } = await mountKnocking(() => [knock()]);

  fireEvent.click(itemOf("a"));
  await waitFor(() => expect(rail.selected()).toBe("a"));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(railCallsTo(app, "share.knocks")).toEqual([]);
});

it("sh22_a_knock_pushed_into_an_open_rail_marks_the_door_and_clears_when_decided", async () => {
  const { app, rail } = await mountRail([door("ws", "idle", "idle", { name: "Audit" })]);

  app.emit(event({ name: "rail.nodesChanged", data: [door("ws", "needs-you", "@alex knocks", { name: "Audit" })] }));
  await rail.settled();
  expect(rowGlyph("Audit").getAttribute("aria-label")).toMatch(/needs-you, @alex knocks/i);

  app.emit(event({ name: "rail.nodesChanged", data: [door("ws", "idle", "idle", { name: "Audit" })] }));
  await rail.settled();
  expect(rowGlyph("Audit").getAttribute("aria-label")).not.toMatch(/knocks/);
});
