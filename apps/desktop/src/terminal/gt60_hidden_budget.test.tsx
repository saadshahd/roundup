import { cleanup } from "@solidjs/testing-library";
import { createRoot } from "solid-js";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { COMPACT_AFTER_MS, HIDDEN_BUDGET_BYTES } from "./hiddenBudget";
import { connectFakeProject, fakeEmulators } from "./paneHarness";
import { createScreens, HIDDEN_RELEASE_MS } from "./screens";
import { info } from "../testing/nodes";

beforeEach(() => { vi.useFakeTimers(); });

afterEach(() => { vi.useRealTimers(); cleanup(); localStorage.clear(); });

const project = async (ids: string[], holds: () => Promise<number>) => {
  const { connected } = await connectFakeProject([], ids.map(id => info(id)));

  await connected.rail.refresh({ terminals: true });

  const { factory, made } = fakeEmulators();
  const compacted: string[] = [];

  const screens = createRoot(() => createScreens(connected, (id, copy) => Object.assign(factory(id, copy), {
    compact: () => { compacted.push(id);

 return holds(); },
  })));

  return {
    screens,
    compacted,
    visit: (id: string) => { screens.show(id, document.createElement("div")); screens.hide(id); },
    alive: () => ids.filter(id => made.has(id) && !made.get(id)?.disposed),
  };
};

const measured = () => vi.advanceTimersByTimeAsync(COMPACT_AFTER_MS);

it("gt60_hidden_gpu_terminals_stay_under_one_budget_across_projects_and_the_oldest_goes_first", async () => {
  const quarter = () => Promise.resolve(HIDDEN_BUDGET_BYTES / 4);
  const one = await project(["a", "b", "c"], quarter);
  const two = await project(["d", "e", "f"], quarter);

  one.visit("a");
  one.visit("b");
  one.visit("c");
  two.visit("d");
  await measured();
  await vi.advanceTimersByTimeAsync(HIDDEN_RELEASE_MS);
  expect([one.alive(), two.alive()]).toEqual([["a", "b", "c"], ["d"]]);

  one.screens.show("a", document.createElement("div"));
  two.visit("e");
  await measured();
  expect([one.alive(), two.alive()]).toEqual([["a", "b", "c"], ["d", "e"]]);

  two.visit("f");
  await measured();
  expect([one.alive(), two.alive()]).toEqual([["a", "c"], ["d", "e", "f"]]);

  one.screens.dispose();
  two.screens.dispose();
});

it("gt60_a_terminal_that_cannot_be_measured_counts_as_an_uncompressed_one", async () => {
  const ids = ["g", "h", "i", "j", "k"];
  const { screens, visit, alive } = await project(ids, () => Promise.reject(new Error("no surface")));

  for (const id of ids) visit(id);

  await measured();
  expect(alive()).toEqual(["h", "i", "j", "k"]);
  screens.dispose();
});

it("gt60_a_terminal_shown_again_at_once_is_not_compressed", async () => {
  const { screens, compacted, visit } = await project(["l"], () => Promise.resolve(0));

  visit("l");
  screens.show("l", document.createElement("div"));
  await measured();
  expect(compacted).toEqual([]);
  screens.dispose();
});
