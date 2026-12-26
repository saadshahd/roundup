import { cleanup, fireEvent, screen, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { OwnedChanges } from "@contracts/agent/OwnedChanges";
import { agent } from "../testing/nodes";
import { mountRail, rowOf } from "../rail/railFixture";
import { COMPARISON, treeRow } from "./noteHarness";

afterEach(cleanup);

const OWNED: OwnedChanges = { groups: [
  { repo: "/p", checkout: "/p", branch: "main", base: "main", base_commit: "1111111", files: [{ path: "own.ts", status: "modified", line: 1, counts: { added: 1, removed: 0 }, blob: null }] },
  { repo: "/p", checkout: "/w", branch: "own/x", base: "main", base_commit: "1111111", files: [{ path: "other.ts", status: "added", line: 1, counts: { added: 2, removed: 0 }, blob: null }, { path: "third.ts", status: "added", line: 1, counts: { added: 1, removed: 0 }, blob: null }] },
] };

it("cwl1c_the_count_opens_onto_its_rows", async () => {
  await mountRail([agent("a", "idle", "ready")], [], () => null, () => false, { pane: true }, [], { name: "p", path: "/p" }, app => {
    app.handlers["agent.ownedChanges"] = () => OWNED;
    app.handlers["agent.compareFile"] = ({ path }) => ({ ...COMPARISON, oldPath: path, newPath: path });
  });

  fireEvent.click(await within(rowOf("a")).findByRole("button", { name: "3 changed files" }));
  await screen.findByRole("region", { name: "Changes" });
  await treeRow("own.ts");
  expect(screen.queryByText(/^No changes against/)).toBeNull();

  const groups = await screen.findByRole("list", { name: "Repositories and branches" });

  const [, second] = within(groups).getAllByRole("button");

  if (!second) throw new Error("The group list has no second group");

  fireEvent.click(second);
  await treeRow("other.ts");
  await treeRow("third.ts");
});
