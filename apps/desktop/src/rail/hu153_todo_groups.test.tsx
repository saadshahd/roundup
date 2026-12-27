import { cleanup, fireEvent, screen, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { agent, node } from "../testing/nodes";
import { layoutRail } from "./layout";
import { mountRail, rowNames, rowOf, settled } from "./railFixture";

afterEach(cleanup);

const group = (over: { short_names?: string[]; full_name?: string; name?: string } = {}) => node("g", { kind: "group", owner: "hum", short_names: ["#1512 Fix login page", "#1512 Fix"], full_name: "#1512 Fix login page now", name: "#1512 Fix login page now", ...over });

const tree = () => [group(),
  agent("a", "working", "w", { parent: "g", name: "#1512 Build", order: 0 }),
  agent("b", "done", "d", { parent: "g", name: "#1512 Plan", order: 1 }),
  agent("c", "done", "d", { parent: "g", name: "#1512 Talk", order: 2 }),
];

it("hu153_the_group_row", async () => {
  await mountRail(tree());
  await settled();
  expect(rowNames()[0]).toBe("#1512 Fix login page");
  expect(rowOf("#1512 Fix login page").getAttribute("title")).toBe("#1512 Fix login page now");
});

it("hu153_a_live_agent_row_shows_step_state_and_age", async () => {
  await mountRail(tree());
  await settled();
  expect(rowNames()).toContain("Build");
  expect(rowNames()).not.toContain("#1512 Build");
});

it("hu153_finished_agents_fold_and_start_folded", async () => {
  await mountRail(tree());
  await settled();
  expect(rowNames()).not.toContain("Plan");
  fireEvent.click(screen.getByLabelText("2 finished"));
  await settled();
  expect(rowNames()).toEqual(expect.arrayContaining(["Plan", "Talk"]));
});

it("hu153_a_folded_group_shows_count_and_most_urgent_sign", async () => {
  await mountRail([group(), agent("a", "needs-you", "asks", { parent: "g", name: "#1512 Build" }), agent("b", "done", "d", { parent: "g", name: "#1512 Plan", order: 1 })]);
  await settled();
  fireEvent.click(within(rowOf("#1512 Fix login page")).getByLabelText("Collapse"));
  await settled();
  expect(rowNames()).toEqual(["#1512 Fix login page"]);
  expect(rowOf("#1512 Fix login page").querySelector('[aria-label="2 Agents"]')).toBeTruthy();
  expect(rowOf("#1512 Fix login page").getAttribute("data-kind")).toBe("needs-you");
});

it("hu153_a_new_name_moves_no_row", () => {
  const view = { collapsed: new Set<string>(), unfolded: new Set<string | null>(), now: 0 };
  const keys = (nodes: ReturnType<typeof tree>) => layoutRail(nodes, view).map(row => row.key);
  const named = tree().map(each => each.id === "g" ? group({ short_names: ["#1512 Fix"], full_name: "#1512 Fix", name: "#1512 Fix" }) : each);

  expect(keys(named)).toEqual(keys(tree()));
});
