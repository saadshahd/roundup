import { cleanup, fireEvent, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { takeRequest } from "../feedbackRequest";
import { agent } from "../testing/nodes";
import { mountRail, rowOf } from "./railFixture";

afterEach(() => {
  cleanup();
  takeRequest();
});

const mountDrafted = () => mountRail([
  { ...agent("a", "working", "go", { name: "alpha" }), feedback_drafts: 3 },
  agent("b", "working", "go", { name: "beta" }),
], [], () => null, () => false, { drawer: true });

it("af2_the_mark_is_a_button_that_opens_the_reports_pane", async () => {
  await mountDrafted();

  const mark = await within(rowOf("alpha")).findByRole("button", { name: "3 reports drafted" });

  expect(within(rowOf("beta")).queryAllByRole("button", { name: /reports? drafted/ }).length).toBe(0);
  expect(document.querySelector(".reports-pane")).toBeNull();
  fireEvent.click(mark);
  await waitFor(() => expect(document.querySelector(".reports-pane")).not.toBeNull());
});
