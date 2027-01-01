import { cleanup, fireEvent, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { OwnedChanges } from "@contracts/agent/OwnedChanges";
import { agent } from "../testing/nodes";
import { mountRail, rowOf } from "../rail/railFixture";
import { COMPARISON, take, treeRow } from "./noteHarness";

afterEach(cleanup);

const GROUP = { repo: "/p", branch: "main", checkout: "/p", base_commit: "1111111" };

const OWNED: OwnedChanges = { groups: [{ ...GROUP, base: "main", files: [{ path: "own.ts", status: "modified", line: 1, counts: { added: 1, removed: 0 }, blob: null }] }] };

it("u7955a_changes_reads_send_the_open_group", async () => {
  const worktree = { worktree: { path: "/w/b", branch: "own/b", base: "main", adopted: false } };

  const { app } = await mountRail([agent("a", "idle", "ready"), agent("b", "idle", "ready", worktree)], [], () => null, () => false, { pane: true }, [], { name: "p", path: "/p" }, app => {
    app.handlers["agent.ownedChanges"] = () => OWNED;
    app.handlers["agent.compareFile"] = ({ path }) => ({ ...COMPARISON, oldPath: path, newPath: path });
    app.handlers["agent.changedFiles"] = () => OWNED.groups[0] ?? { files: [] };
  });

  const sent = (method: string) => app.calls.filter(call => call.method === method).map(call => call.params);

  fireEvent.click(await within(rowOf("a")).findByRole("button", { name: "1 changed file" }));
  take(await treeRow("own.ts"));

  await waitFor(() => expect(sent("agent.repeatScan")).toEqual([{ id: "a", group: GROUP }]));
});
