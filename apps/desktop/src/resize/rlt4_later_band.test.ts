import { flush } from "solid-js";
import { afterEach, expect, it } from "vitest";
import { saveViewer, viewer } from "./viewer";

afterEach(() => { localStorage.clear(); });

it("rlt4_the_band_starts_collapsed_and_remembers_open_state", () => {
  expect(viewer().later).toBe(false);
  saveViewer({ later: true });
  flush();
  expect(viewer().later).toBe(true);
  expect(viewer().sections).toEqual([]);
});
