import { cleanup, fireEvent, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import type { Pad } from "@contracts/pad/Pad";
import { AGENT, padOf } from "../pads/padsFixture";
import { agent, event, workstream } from "../testing/nodes";
import { copy } from "./copy";
import { mountRail, rowOf } from "./railFixture";

afterEach(cleanup);

const needing = (name: string, home: string | null, at: number, why: string): Pad => ({ ...padOf(name, AGENT), home, need: { kind: "read", why, by: { kind: "agent", id: "gone-child", parent: null }, at } });

const tree = [workstream("w"), agent("c", "idle", "waiting", { parent: "w" }), workstream("v")];

const mark = (name: string) => within(rowOf(name)).queryByRole("button", { name: /needs? you/i });

const twoNeeds = () => [needing("old", "w", 1, "read the plan"), needing("new", "w", 2, "choose one"), needing("elsewhere", "v", 5, "other"), padOf("quiet", AGENT)];

it("pa7_two_needs_in_one_workstream_one_on_a_removed_agents_pad_give_two_on_its_door_row", async () => {
  await mountRail(tree, [], undefined, undefined, {}, twoNeeds());
  await waitFor(() => expect(mark("w")?.textContent).toBe("▤ 2"));
  await waitFor(() => expect(mark("v")?.textContent).toBe("▤ 1"));
  expect(mark("c")).toBeNull();
});

it("pa7_a_click_on_the_mark_opens_the_newest_pad_in_the_centre", async () => {
  const { connected } = await mountRail(tree, [], undefined, undefined, {}, twoNeeds());
  const open = vi.spyOn(connected.padCentre, "open").mockImplementation(() => undefined);

  await waitFor(() => expect(mark("w")).not.toBeNull());
  fireEvent.click(mark("w")!);
  expect(open).toHaveBeenCalledTimes(1);
  expect(open.mock.calls[0]?.[0]).toBe("new");
  expect(rowOf("w").getAttribute("aria-selected")).not.toBe("true");
});

it("pa7_the_tooltip_shows_the_newest_needs_why", async () => {
  await mountRail(tree, [], undefined, undefined, {}, twoNeeds());
  await waitFor(() => expect(mark("w")).not.toBeNull());
  expect(mark("w")?.getAttribute("aria-label")).toContain("choose one");
  fireEvent.focus(mark("w")!);
  await waitFor(() => expect(document.body.textContent).toContain("choose one"));
});

it("pa7_no_need_shows_no_mark", async () => {
  await mountRail(tree, [], undefined, undefined, {}, [padOf("quiet", AGENT)]);
  await waitFor(() => expect(rowOf("w")).toBeTruthy());
  expect(mark("w")).toBeNull();
  expect(rowOf("w").querySelector("[data-slot=needs]")).not.toBeNull();
});

it("pa7_clearing_one_need_gives_one", async () => {
  let pads = twoNeeds();
  const { app } = await mountRail(tree, [], undefined, undefined, {}, [], undefined, fake => {
    fake.handlers["pad.list"] = () => pads;
    fake.handlers["pad.get"] = ({ name }) => pads.find(pad => pad.name === name)!;
  });

  await waitFor(() => expect(mark("w")?.textContent).toBe("▤ 2"));
  pads = pads.map(pad => pad.name === "new" ? { ...padOf("new", AGENT), home: "w", revision: 2 } : pad);
  app.emit(event({ name: "pad.changed", data: { name: "new" } }));
  await waitFor(() => expect(mark("w")?.textContent).toBe("▤ 1"));
});
