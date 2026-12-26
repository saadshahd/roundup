import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { mountTodos, todo } from "./testHarness";

afterEach(cleanup);

const fold = (name: RegExp) => screen.getByRole("button", { name });

it("tl2_fold_lines_count_their_places", async () => {
  await mountTodos([todo(1), todo(2), todo(3, { done: true })]);

  await waitFor(() => expect(fold(/^2 to come/).getAttribute("aria-expanded")).toBe("true"));
  expect(fold(/^1 done/).getAttribute("aria-expanded")).toBe("false");
});

it("tl2_a_fold_line_toggles_from_anywhere_on_it", async () => {
  await mountTodos([todo(1), todo(3, { done: true })]);
  const done = await screen.findByRole("button", { name: /^1 done/ });

  fireEvent.click(done);
  await waitFor(() => expect(done.getAttribute("aria-expanded")).toBe("true"));
  fireEvent.click(done);
  await waitFor(() => expect(done.getAttribute("aria-expanded")).toBe("false"));
});
