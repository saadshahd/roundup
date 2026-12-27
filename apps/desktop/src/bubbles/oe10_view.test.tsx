import { cleanup, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import { info } from "../testing/nodes";
import { viewedTerminal } from "../testing/viewFrames";
import { lazyXtermEmulators } from "../terminal/lazyEmulator";
import { mountBubbles } from "./bubblesFixture";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  localStorage.clear();
  delete window.__ROUNDUP_ONE_ENGINE__;
});

it.each([true, false])("oe10_a_bubble_takes_a_view_only_with_one_engine_%s_and_leaves_none_behind", async (on) => {
  window.__ROUNDUP_ONE_ENGINE__ = on;
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} }));

  const { app } = await mountBubbles("w", [info("2", { owner: "w", title: "zsh" })], undefined, true, (fake) => {
    viewedTerminal("2", { cols: 40, rows: 5, lines: ["one"] }).serve(fake);
  }, lazyXtermEmulators());

  const kinds = () => app.outputSubscriptions.filter(({ id, released }) => id === "2" && !released).map(({ view }) => view === true);

  await waitFor(() => expect(kinds()).toEqual([on]));
  cleanup();
  await waitFor(() => expect(kinds()).not.toContain(true));
});
