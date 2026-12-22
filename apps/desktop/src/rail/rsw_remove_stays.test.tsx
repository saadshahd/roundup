import type { RailNode } from "@contracts/agent/RailNode";
import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { answerQuestion } from "../shelf/bulkQuestionHarness";
import { agent, door, event } from "../testing/nodes";
import { chooseAction, mountRail, rowOf, settled } from "./railFixture";

afterEach(cleanup);

const CHORD = { key: "Backspace", code: "Backspace", metaKey: true, shiftKey: true };

const child = (id: string, parent: string, order: number) => agent(id, "idle", "x", { parent, order });

/** Workstream A holding a1 and a2, above Workstream B holding b1, on a fake Daemon that removes rows. */
const mount = async () => {
  const tree: RailNode[] = [door("A", "idle", "x", { order: 0 }), child("a1", "A", 0), child("a2", "A", 1), door("B", "idle", "x", { order: 1 }), child("b1", "B", 0)];
  const mounted = await mountRail(tree);

  const drop = (ids: readonly string[]) => {
    for (const id of ids) tree.splice(tree.findIndex(node => node.id === id), 1);
  };

  // SAFETY: the fake Daemon's receipt carries only the fields the App reads.
  const receipt = (ids: readonly string[], operation: string) => (drop(ids), { removed: ids, kept: [], deletion: { project: "p", id: operation, operation, restored: false, restoration: {} } }) as never;
  mounted.app.handlers["rail.remove"] = ({ id, operation }) => receipt([id], operation ?? "");
  mounted.app.handlers["rail.removeSelection"] = ({ ids, operation }) => receipt(ids, operation ?? "");

  const open = async (id: string) => {
    fireEvent.click(rowOf(id));
    await settled();
    expect(mounted.rail.selected()).toBe(id);
  };

  const removedElsewhere = async (id: string) => {
    drop([id]);
    mounted.app.emit(event({ name: "rail.changed" }));
    await settled();
  };

  const gone = async (...ids: string[]) => {
    await waitFor(() => { for (const id of ids) expect(mounted.rail.nodes.some(node => node.id === id)).toBe(false); });
    await settled();
  };

  return { ...mounted, open, removedElsewhere, gone };
};

it("rsw1_the_chord_on_the_last_row_of_a_workstream_stays_in_it", async () => {
  const { rail, open, gone } = await mount();
  await open("a2");

  fireEvent.keyDown(rowOf("a2"), CHORD);
  await gone("a2");

  expect(rail.selected()).toBe("a1");
});

it("rsw1_the_menu_remove_selects_the_neighbour_and_then_the_workstream", async () => {
  const { app, rail, open, gone } = await mount();
  await open("a2");

  await chooseAction(app, "a2", "Remove");
  await gone("a2");
  expect(rail.selected()).toBe("a1");

  await chooseAction(app, "a1", "Remove");
  await gone("a1");
  expect(rail.selected()).toBe("A");
});

it("rsw1_remove_all_of_a_workstreams_rows_selects_the_workstream", async () => {
  const { app, rail, open, gone } = await mount();
  await open("a1");

  fireEvent.click(rowOf("a2"), { metaKey: true });
  await settled();
  fireEvent.contextMenu(rowOf("a2"));
  await app.pickMenu("Remove all");
  await answerQuestion(true);
  await gone("a1", "a2");

  await waitFor(() => expect(rail.selected()).toBe("A"));
});

it("rsw1_a_row_removed_elsewhere_leaves_the_selection_in_its_workstream", async () => {
  const { rail, open, removedElsewhere } = await mount();
  await open("a2");

  await removedElsewhere("a2");
  expect(rail.selected()).toBe("a1");

  await removedElsewhere("a1");
  expect(rail.selected()).toBe("A");
});

it("rsw1_removing_a_row_of_another_workstream_keeps_the_open_row", async () => {
  const { rail, open, gone } = await mount();
  await open("a1");

  fireEvent.contextMenu(rowOf("b1"));
  await settled();
  fireEvent.keyDown(rowOf("b1"), CHORD);
  await gone("b1");

  expect(rail.selected()).toBe("a1");
});

it("rsw1_a_failed_removal_in_another_workstream_keeps_the_open_row", async () => {
  const { app, rail, open } = await mount();
  app.handlers["rail.remove"] = () => { throw new Error("refused"); };

  await open("a1");

  fireEvent.contextMenu(rowOf("b1"));
  await settled();
  fireEvent.keyDown(rowOf("b1"), CHORD);
  await waitFor(() => expect(app.calls.some(call => call.method === "rail.remove")).toBe(true));
  await settled();

  expect(rail.selected()).toBe("a1");
});
