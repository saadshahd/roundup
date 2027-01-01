import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { agent, workstream } from "../../testing/nodes";
import { mountRail, railCallsTo, rowOf } from "../railFixture";

afterEach(cleanup);

it("u367_removal_states_what_goes_and_what_stays", async () => {
  const { app } = await mountRail([
    workstream("chosen"),
    agent("running", "working", "busy", { parent: "chosen" }),
    agent("finished", "done", "finished", { parent: "chosen" }),
  ]);

  fireEvent.contextMenu(rowOf("chosen"));
  await app.pickMenu("Remove");
  await waitFor(() => expect(app.questions).toHaveLength(1));
  const goes = app.questions[0]?.message ?? "";
  expect(goes).toContain("finished");
  expect(goes).toContain("running");
  expect(railCallsTo(app, "rail.remove")).toEqual([]);
});
