import { cleanup, fireEvent, screen, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { OwnedChanges } from "@contracts/agent/OwnedChanges";
import { agent } from "../testing/nodes";
import { mountRail, rowOf } from "../rail/railFixture";
import { copy } from "./copy";
import { COMPARISON, treeRow } from "./noteHarness";

afterEach(cleanup);

const tree = (name: string) => ({ worktree: { path: `/w/${name}`, branch: `own/${name}`, base: "main", adopted: false } });

const OWNED: OwnedChanges = { groups: [
  { repo: "/p", checkout: "/p", branch: "main", base: "main", base_commit: "1111111", files: [{ path: "own.ts", status: "modified", line: 1, counts: { added: 1, removed: 0 }, blob: null }] },
  { repo: "/q", checkout: "/q", branch: "own/x", base: "main", base_commit: "1111111", files: [{ path: "other.ts", status: "added", line: 1, counts: { added: 2, removed: 0 }, blob: null }] },
] };

const LISTS = { tree: ["tree.ts", "loose.ts"], branch: ["branch.ts"] } as const;

const open = async (nodes = [agent("a", "idle", "ready", tree("a")), agent("b", "idle", "ready", tree("b"))]) => {
  const mounted = await mountRail(nodes, [], () => null, () => false, { pane: true }, [], { name: "p", path: "/p" }, app => {
    app.handlers["agent.ownedChanges"] = () => OWNED;
    // SAFETY: the handler is only reached with the two non-Changes targets, the keys of LISTS.
    app.handlers["agent.changedFiles"] = ({ to }) => ({ files: LISTS[to as "tree" | "branch"].map(path => ({ path, status: "modified", line: 1, counts: { added: 3, removed: 1 }, blob: null })) });
    app.handlers["agent.compareFile"] = ({ path }) => ({ ...COMPARISON, oldPath: path, newPath: path });
  });

  fireEvent.click(await within(rowOf("a")).findByRole("button", { name: "2 changed files" }));
  await screen.findByRole("region", { name: "Changes" });

  return mounted;
};

// SAFETY: rows matched by [data-row=file] are HTMLElements
const rowNames = () => [...document.querySelectorAll(".changes-tree [data-row=file]")].map(row => (row as HTMLElement).dataset.path);

it("u8333a_the_view_lists_changes_and_offers_no_tree_or_branch", async () => {
  const { app } = await open();

  await treeRow("own.ts");
  expect(app.calls.map(call => call.method)).not.toContain("agent.changedFiles");
  expect(app.calls.map(call => call.method)).toContain("agent.ownedChanges");
  expect(rowNames()).not.toContain("tree.ts");
});
