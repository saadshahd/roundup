import { createRoot, createSignal, flush } from "solid-js";
import { expect, it } from "vitest";
import type { ChangedFile } from "@contracts/agent/ChangedFile";
import { createLensed } from "./ChangesView";
import { groupLens, LENSES } from "./lens";
import { file } from "./viewHarness";

it("dc9841c_a_files_change_regroups_without_a_lens_memo_map", () => {
  const first = [file("a/x.ts")];
  const second = [file("a/x.ts"), file("b/y.test.ts")];
  const [files, setFiles] = createSignal<readonly ChangedFile[]>(first);
  const off = createRoot(dispose => dispose);
  const lensed = createRoot(() => createLensed(files));
  const regrouped = () => LENSES.map(lens => lensed(lens));

  expect(regrouped()).toEqual(LENSES.map(lens => groupLens(first, lens)));

  setFiles(second);
  flush();

  expect(regrouped()).toEqual(LENSES.map(lens => groupLens(second, lens)));
  expect(lensed("tests").modules.length).toBe(1);
  off();
});
