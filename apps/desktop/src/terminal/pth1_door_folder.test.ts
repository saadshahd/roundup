import { expect, it } from "vitest";
import { door } from "../testing/nodes";
import { mountTodos } from "../todos/testHarness";
import { createOpener } from "./open";
import { createFailures } from "./failures";

it("pth1b_door_terminal_uses_the_doors_folder", async () => {
  const node = door("w", "idle", "ready", { worktree: { path: "/w/door", branch: "b", base: "main", adopted: false } });
  const m = await mountTodos([], true, [node]);
  await createOpener(m.connected, createFailures())(node.terminal_id ?? "", { kind: "path", path: "src/plan.ts", line: null });
  expect(m.app.openedTargets[0]).toMatchObject({ path: "/w/door/src/plan.ts" });
});
