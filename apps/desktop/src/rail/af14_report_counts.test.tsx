import { cleanup, waitFor, within } from "@solidjs/testing-library";
import type { RailNode } from "@contracts/agent/RailNode";
import { afterEach, expect, it } from "vitest";
import { takeRequest } from "../feedbackRequest";
import { agent } from "../testing/nodes";
import { mountRail, rowOf } from "./railFixture";

afterEach(() => {
  cleanup();
  takeRequest();
});

const counts = (a: number, b: number): RailNode[] => [
  { ...agent("a", "working", "go", { name: "alpha" }), feedback_drafts: a },
  { ...agent("b", "working", "go", { name: "beta" }), feedback_drafts: b },
];

const mark = (n: number) => `${n} ${n === 1 ? "report" : "reports"} drafted`;

const face = (n: number) => `🐞 ${n}`;

const slot = (name: string) => {
  const found = rowOf(name).querySelector<HTMLElement>('[data-slot="report"]');

  if (!found) throw new Error(`no report slot on ${name}`);

  return found;
};

it("af14_the_mark_counts_the_drafts_that_include_the_agent", async () => {
  await mountRail(counts(1, 12));

  expect(within(slot("alpha")).getByRole("button", { name: mark(1) }).textContent).toBe(face(1));
  expect(within(slot("beta")).getByRole("button", { name: mark(12) }).textContent).toBe(face(12));
});

it("af14_a_new_draft_shifts_nothing_and_raises_nothing", async () => {
  let tree = counts(0, 0);

  const { app } = await mountRail([], [], () => null, () => false, {}, [], undefined, (fake) => {
    fake.handlers["rail.tree"] = () => tree;
  });

  await waitFor(() => expect(rowOf("alpha")).toBeTruthy());

  const raised = () => document.querySelectorAll('[role="dialog"], [role="alert"], [role="status"]').length;
  const rows = document.querySelectorAll(".rail-row").length;
  const raisedBefore = raised();

  expect(slot("alpha").textContent).toBe("");
  tree = counts(1, 0);
  app.emit({ actor: { kind: "user", id: "you", parent: null }, name: "feedback.drafted", data: { agent: "a", drafts: ["d1"] } });
  await waitFor(() => expect(within(slot("alpha")).getByRole("button", { name: mark(1) }).textContent).toBe(face(1)));

  expect(document.querySelector(".feedback-form")).toBeNull();
  expect(raised()).toBe(raisedBefore);
  expect(document.querySelectorAll(".rail-row").length).toBe(rows);
  expect(slot("beta").textContent).toBe("");
});
