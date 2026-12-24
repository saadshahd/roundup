import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import { mountCentre } from "../testing/centreFixture";

afterEach(cleanup);

const stopped: RailNode = { id: "ext:/hum", name: "hum", parent: null, order: 0, kind: "extension", state: "stopped", health: null, panel: true };

it("hu127_off_shows_turn_on", async () => {
  const { app } = await mountCentre([stopped], { select: stopped.id, prepare: app => { app.handlers["extension.setOn"] = () => ({ waiting: [] }); } });

  fireEvent.click(await screen.findByRole("button", { name: "Turn on Hum" }));

  await waitFor(() => expect(app.calls.filter(call => call.method === "extension.setOn")).toHaveLength(1));
});
