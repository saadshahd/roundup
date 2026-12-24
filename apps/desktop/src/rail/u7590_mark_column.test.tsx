import { cleanup, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { agent, workstream } from "../testing/nodes";
import { todo } from "../todos/testHarness";
import { itemOf, mountRail } from "./railFixture";

afterEach(cleanup);

const column = (name: string) => itemOf(name).dataset.marks;

const tree = () => [
  workstream("w1", { name: "busy", order: 0 }),
  agent("a1", "working", "go", { name: "alpha", parent: "w1", order: 0 }),
  agent("a2", "working", "go", { name: "beta", parent: "w1", order: 1 }),
  workstream("w2", { name: "quiet", order: 1 }),
  agent("b1", "working", "go", { name: "gamma", parent: "w2", order: 0 }),
];

it("u7590a_a_group_holds_the_mark_column_only_while_a_sibling_has_a_mark", async () => {
  await mountRail(tree(), [], undefined, undefined, {}, [], undefined, (app) => {
    app.handlers["todo.list"] = () => [todo(1, { creator: { kind: "agent", id: "a1", parent: null } })];
  });

  await waitFor(() => expect(column("alpha")).toBe("kept"));
  expect(column("beta")).toBe("kept");
  expect(column("gamma")).toBe("none");
  expect(column("busy")).toBe("none");
});
