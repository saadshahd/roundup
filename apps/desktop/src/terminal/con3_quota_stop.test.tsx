import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import type { EnginesStatus } from "@contracts/engines/EnginesStatus";
import { door, mode, node } from "../testing/nodes";
import { engineRow, enginesStatus, outLimit } from "../testing/enginesStatus";
import { mountRailAndPane } from "./paneHarness";

afterEach(() => { cleanup(); vi.useRealTimers(); });

const SESSION = "11111111-2222-4333-8444-555555555555";

const stopped = (id: string): RailNode => node(id, { terminal_id: null, can_resume: true, has_conversation: true, engine: "claude-code", overview: { program: "Claude Code", id: SESSION } });

const soon = () => Math.floor(Date.now() / 1000) + 600;

const exhausted = (next: string | null = "codex", wait = null as EnginesStatus["wait"]) =>
  enginesStatus([engineRow("claude-code", "Claude", { limits: outLimit(soon()) }), engineRow("codex", "Codex")], next, wait);

const mount = async (tree: RailNode[], status: EnginesStatus, select = tree[0]!.id) => {
  const mounted = await mountRailAndPane(tree);

  mounted.app.handlers["rail.tree"] = () => structuredClone(tree);
  mounted.app.handlers["engines.status"] = () => status;
  mounted.connected.rail.select(select);
  flush();

  return mounted;
};

const calls = (app: { calls: { method: string; params: unknown }[] }, ...methods: string[]) => app.calls.filter(call => methods.includes(call.method)).map(call => call.params);

const PICKS = ["agent.pickUp", "rail.startDoor", "agent.restartMode"];

it("con3_a_quota_stop_offers_continue_on_the_next_pick", async () => {
  await mount([stopped("a")], exhausted());

  expect(await screen.findByText("Claude limit reached")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Continue on Codex" })).toBeTruthy();
  expect(document.querySelector(".quota-stop")?.textContent).not.toMatch(/[$€£%]|tokens/i);
});

it("con3_the_button_calls_pickup_with_the_pick_engine", async () => {
  const { app } = await mount([stopped("a")], exhausted());
  app.handlers["agent.pickUp"] = () => ({ started: [], failed: [] });

  fireEvent.click(await screen.findByRole("button", { name: "Continue on Codex" }));

  await waitFor(() => expect(calls(app, ...PICKS)).toEqual([{ id: "a", scope: null, engine: "codex" }]));
});

it("con3_no_pick_shows_when_the_engine_is_back", async () => {
  const back = soon();
  await mount([stopped("a")], exhausted(null, { engine: "claude-code", label: "Claude", back }));

  expect((await screen.findByText(/^Claude limit reached · back \d\d:\d\d/)).textContent).toContain("back");
  expect(screen.queryByRole("button", { name: /Continue on/ })).toBeNull();
  cleanup();

  const fine = await mount([stopped("a")], enginesStatus([engineRow("claude-code", "Claude"), engineRow("codex", "Codex")], "codex"));
  await waitFor(() => expect(calls(fine.app, "engines.status").length).toBeGreaterThan(0));
  await fine.connected.rail.settled();

  expect(screen.queryByText(/limit reached/)).toBeNull();
  expect(screen.queryByRole("button", { name: /Continue on/ })).toBeNull();
});

it("con3_a_stop_that_is_not_quota_shows_no_button", async () => {
  const { app } = await mount([stopped("a")], enginesStatus([engineRow("claude-code", "Claude", { failed: "offline" }), engineRow("codex", "Codex")], "codex"));
  await waitFor(() => expect(calls(app, "engines.status").length).toBeGreaterThan(0));

  expect(screen.queryByText(/limit reached/)).toBeNull();
  expect(screen.queryByRole("button", { name: /Continue on/ })).toBeNull();
});

it("con3_a_door_and_a_mode_call_their_own_method", async () => {
  const doorNode = door("w", "done", "stopped", { engine: "claude-code", has_conversation: true, terminal_id: null });
  const first = await mount([doorNode], exhausted());
  first.app.handlers["rail.startDoor"] = () => doorNode;

  fireEvent.click(await screen.findByRole("button", { name: "Continue on Codex" }));
  await waitFor(() => expect(calls(first.app, ...PICKS)).toMatchObject([{ id: "w", engine: "codex" }]));
  expect(calls(first.app, "rail.startDoor")).toHaveLength(1);
  cleanup();

  const modeNode = mode("m", "saved", { engine: "claude-code", terminal_id: null, has_conversation: true });
  const second = await mount([modeNode], exhausted());
  second.app.handlers["agent.restartMode"] = () => modeNode;

  fireEvent.click(await screen.findByRole("button", { name: "Continue on Codex" }));
  await waitFor(() => expect(calls(second.app, ...PICKS)).toMatchObject([{ id: "m", engine: "codex" }]));
});

it("con4_a_quota_stop_starts_nothing_until_a_click", async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "setInterval", "Date"] });
  const { app } = await mount([stopped("a")], exhausted());

  await vi.advanceTimersByTimeAsync(1);
  expect(screen.queryByRole("button", { name: "Continue on Codex" })).not.toBeNull();
  await vi.advanceTimersByTimeAsync(2 * 3600 * 1000);

  expect(calls(app, ...PICKS)).toEqual([]);
});
