import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import type { EnginesStatus } from "@contracts/engines/EnginesStatus";
import type { EngineRow } from "@contracts/engines/EngineRow";
import { afterEach, expect, it, vi } from "vitest";
import { AppSettings } from "./AppSettings";
import { createFakeApp } from "../testing/fakeApp";
import { Sortable } from "../ui/sortable";
import { ToastHost } from "../testing/toastHost";

afterEach(() => { cleanup(); localStorage.clear(); vi.restoreAllMocks(); });

const row = (engine: string, label: string, patch: Partial<EngineRow> = {}): EngineRow => ({ engine, label, plan: "Max", installed: true, on: true, free: false, limits: [], read_at: Math.floor(Date.now() / 1000) - 60, failed: null, reserved: false, models: [], signed_in: null, install_url: "https://example.com/install", ...patch });

const ordered = (): EnginesStatus => ({
  pick: null, wait: null, read_at: Math.floor(Date.now() / 1000) - 60, sessions: [], counting_since: null,
  engines: [row("claude-code", "Claude Code"), row("codex", "Codex"), row("opencode", "OpenCode", { free: true })],
});

it("u11246h_a_drag_move_calls_engines_set_order_once", async () => {
  const root = vi.spyOn(Sortable, "Root");
  const app = createFakeApp();
  app.handlers["engines.status"] = ordered;
  render(() => <ToastHost><AppSettings app={app} project={() => "/p"} /></ToastHost>);
  await Promise.resolve();
  window.dispatchEvent(new Event("open-app-settings"));
  await screen.findByLabelText("Settings", { selector: "section" });
  fireEvent.click(await screen.findByRole("tab", { name: "Engines" }));
  await within(await screen.findByRole("tabpanel", { name: "Engines" })).findByRole("group", { name: "Codex" });
  const dropped = root.mock.calls.at(-1)?.[0].onOrderChange;
  expect(dropped).toBeTypeOf("function");
  dropped?.(["codex", "claude-code"], "codex");
  await waitFor(() => expect(app.calls.filter(call => call.method === "engines.setOrder").map(call => call.params)).toEqual([{ order: ["codex", "claude-code", "opencode"] }]));
});
