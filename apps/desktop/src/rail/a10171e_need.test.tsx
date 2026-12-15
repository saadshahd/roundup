import { cleanup } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { agent } from "../testing/nodes";
import { mountRail, rowOf } from "./railFixture";

afterEach(cleanup);

it("a10171e_the_row_shows_the_need_text", async () => {
  await mountRail([
    agent("a", "idle", "ready", { pr_need: "conflicts", pr_number: 7 }),
    agent("b", "idle", "ready", { pr_need: "behind", pr_number: 8 }),
    agent("c", "idle", "ready", { pr_need: "check-failed", pr_number: 9 }),
  ]);

  const needs = ["a", "b", "c"].map(id => rowOf(id).querySelector("[data-need]")?.getAttribute("data-need"));
  expect(needs).toEqual(["conflicts", "behind", "check-failed"]);
});

it("a10171e_a_clean_pr_shows_none", async () => {
  await mountRail([agent("a", "idle", "ready")]);

  expect(rowOf("a").querySelector("[data-need]")).toBeNull();
});
