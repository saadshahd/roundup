import { cleanup, screen } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { itemsMatching } from "../switcher/entries";
import { AGENT, openShelf, padOf } from "./padsFixture";

afterEach(cleanup);

it("pa19_a_pickup_note_row_reads_pickup_note_and_the_agents_rail_name", async () => {
  const note = padOf(`note-${AGENT.id}`, AGENT);
  const { connected } = await openShelf([note], true);

  await screen.findByText("Pickup note · auth-refactor");
  expect(screen.queryByText(note.name)).toBeNull();
  expect(note.name).toBe(`note-${AGENT.id}`);

  const entries = itemsMatching(connected.rail.nodes, [], [note], "pickup");

  expect(entries.map((entry) => entry.label)).toEqual(["Pickup note · auth-refactor"]);
  expect(entries[0]?.kind === "pad" && entries[0].pad.name).toBe(note.name);
});
