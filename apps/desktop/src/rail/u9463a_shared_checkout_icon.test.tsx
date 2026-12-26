import { cleanup, fireEvent, screen, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { OwnedChanges } from "@contracts/agent/OwnedChanges";
import { agent } from "../testing/nodes";
import { mountRail, rowOf } from "./railFixture";

afterEach(cleanup);

const SHARED: OwnedChanges = { groups: [
  { repo: "/p", checkout: "/p", branch: "feature", base: "since the Agent started", base_commit: "1111111", files: [
    { path: "edited.ts", status: "modified", line: 1, counts: null, blob: null },
    { path: "committed.ts", status: "added", line: 1, counts: null, blob: null },
  ] },
] };

it("u9463a_the_row_of_a_shared_checkout_agent_shows_the_icon", async () => {
  await mountRail([agent("a", "idle", "ready")], [], () => null, () => false, { pane: true }, [], { name: "p", path: "/p" }, app => { app.handlers["agent.ownedChanges"] = () => SHARED; });

  fireEvent.click(await within(rowOf("a")).findByRole("button", { name: "2 changed files" }));
  await screen.findByRole("region", { name: "Changes" });
});
