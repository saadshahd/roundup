import { cleanup, fireEvent, screen } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { agent } from "../testing/nodes";
import { openTabs, path, tab } from "./stripFixture";

beforeEach(() => {
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(20);
  vi.spyOn(document.documentElement, "clientWidth", "get").mockReturnValue(1024);
  vi.spyOn(document.documentElement, "clientHeight", "get").mockReturnValue(768);
});

afterEach(() => { cleanup(); vi.restoreAllMocks(); localStorage.clear(); });

it("act1d_tab_shows_a_failed_pick_up", async () => {
  const { app } = await openTabs({ api: [agent("orchid", "done", "x", { terminal_id: null, can_pick_up: true })] });
  app.of(path("api")).handlers["agent.pickUp"] = () => ({ started: [], failed: [{ id: "orchid", error: "the engine is not installed" }] });
  fireEvent.contextMenu(tab("api"), { clientX: 40, clientY: 10 });
  await app.pickMenu("Pick up 1 stopped Agent");
  await screen.findByText(/orchid: the engine is not installed/);
});
