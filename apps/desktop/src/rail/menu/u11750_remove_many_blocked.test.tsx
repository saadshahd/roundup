import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { flush } from "solid-js";
import { workstream } from "../../testing/nodes";
import { mountRail, railCallsTo, rowOf, settled } from "../railFixture";

afterEach(cleanup);

const lost = () => { throw new Error("link lost"); };

const removeMany = async (count: number) => {
  const ids = Array.from({ length: count }, (_, index) => `w${index}`);
  const mounted = await mountRail(ids.map(id => workstream(id, { name: `Name ${id}` })));
  const { app, connected } = mounted;
  app.handlers["rail.remove"] = lost;
  app.handlers["rail.removeSelection"] = lost;
  app.handlers["rail.deletion"] = () => null;
  await settled();

  fireEvent.click(rowOf("Name w0"));

  for (const id of ids.slice(1)) fireEvent.click(rowOf(`Name ${id}`), { metaKey: true });

  await waitFor(() => expect(document.querySelectorAll(".rail-row[data-selected]")).toHaveLength(count));
  rowOf("Name w0").focus();
  fireEvent.keyDown(rowOf("Name w0"), { key: "Backspace", code: "Backspace", metaKey: true, shiftKey: true });
  const history = connected.drafts.undo;
  await waitFor(() => expect(history.feedbackFailure()).toBe("link lost"));
  await history.removeTodos([1], "todos");

  return { app, history };
};

it.each([[1, "Remove Name w0 is unconfirmed."], [2, "Remove Name w0 and 1 more is unconfirmed."], [8, "Remove Name w0 and 7 more is unconfirmed."]] as const)("u11750a_unconfirmed_removal_of_many_names_first_and_count_%i", async (count, line) => {
  const { history } = await removeMany(count);
  const text = history.feedbackFailure();
  expect(text).toBe(`${line} Press Check deletion to check it, or Dismiss to leave it.`);
  expect(text).not.toContain("Name w1");
});

it.each(["check", "dismiss"] as const)("u11750b_check_or_dismiss_of_a_counted_removal_unblocks_remove_%s", async way => {
  const { app, history } = await removeMany(8);
  const sent = () => railCallsTo(app, "rail.removeSelection").length;
  expect(history.feedbackFailure()).toContain("and 7 more");

  if (way === "check") {
    app.handlers["rail.deletion"] = ({ operation }) => ({ removed: [], kept: [], deletion: { project: "p", id: "x", operation, restored: false } });
    expect(await history.retryDelete()).toBe(true);
    expect(railCallsTo(app, "rail.deletion").length).toBeGreaterThan(0);
  } else {
    history.dismiss();
    flush();
  }

  expect(history.uncertain()).toBe(false);
  const before = sent();
  app.handlers["rail.removeSelection"] = () => ({ removed: [], kept: [], deletion: { project: "p", id: "y", operation: "o", restored: false } });
  expect(await history.removeRailSelection(["w0", "w1"], "Name w0 and 1 more", "rail")).toBe(true);
  expect(sent()).toBe(before + 1);
});
