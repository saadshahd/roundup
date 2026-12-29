import { copy } from "../copy";
import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { agent, door, mode } from "../../testing/nodes";
import { enginesStatus, engineRow, outLimit } from "../../testing/enginesStatus";
import { exitedTerminal, mountRail, railCallsTo, rowOf } from "../railFixture";

afterEach(cleanup);

const open = (name: string) => fireEvent.contextMenu(rowOf(name), { clientX: 120, clientY: 80 });

const tomorrow = () => Math.floor(Date.now() / 1000) + 30 * 3600;

const status = enginesStatus([
  engineRow("claude-code", "Claude Code"),
  engineRow("codex", "Codex"),
  engineRow("opencode", "OpenCode"),
  engineRow("agy", "Agy", { on: false }),
  engineRow("gone", "Gone", { installed: false }),
], "codex");

const labelsOf = (app: Awaited<ReturnType<typeof mountRail>>["app"]) =>
  app.shownMenus.at(-1)?.items.find(item => item.label === copy.continueOn)?.children?.map(item => item.label) ?? [];

const stoppedAgent = () => agent("a", "done", "stopped", { engine: "claude-code", can_resume: true, has_conversation: true, can_pick_up: true });

const mountWith = async (tree: Parameters<typeof mountRail>[0], rows = status, terminals: Parameters<typeof mountRail>[1] = []) => {
  const mounted = await mountRail(tree, terminals, undefined, undefined, {}, [], undefined, app => { app.handlers["engines.status"] = () => rows; });
  await mounted.rail.settled();

  return mounted;
};

it("con1_continue_on_lists_the_other_engines_in_status_order", async () => {
  const { app } = await mountWith([stoppedAgent()], status, [exitedTerminal("a", 0)]);

  open("a");

  expect(labelsOf(app).map(label => label.split(" · ")[0])).toEqual(["Codex", "OpenCode"]);
});

it("con1_the_pick_is_marked_next", async () => {
  const { app } = await mountWith([stoppedAgent()], status, [exitedTerminal("a", 0)]);

  open("a");

  expect(labelsOf(app)).toEqual(["Codex · next", "OpenCode"]);
});

it("con1_a_click_calls_the_method_of_its_row", async () => {
  const exited = [exitedTerminal("a", 0)];
  const agentRow = await mountWith([stoppedAgent()], status, exited);
  agentRow.app.handlers["agent.pickUp"] = () => ({ started: [], failed: [] });

  open("a");
  await agentRow.app.pickMenu("Codex · next");
  await waitFor(() => expect(railCallsTo(agentRow.app, "agent.pickUp")).toEqual([{ id: "a", scope: null, engine: "codex" }]));
  cleanup();

  const doorRow = await mountWith([door("w", "idle", "ready", { engine: "claude-code", has_conversation: true })]);
  doorRow.app.handlers["rail.startDoor"] = () => door("w", "working", "starting");

  open("w");
  await doorRow.app.pickMenu("OpenCode");
  await waitFor(() => expect(railCallsTo(doorRow.app, "rail.startDoor")).toMatchObject([{ id: "w", engine: "opencode" }]));
  cleanup();

  const modeRow = await mountWith([mode("m", "saved", { engine: "claude-code", status: { kind: "idle", label: "", since: 0, finished: "0" }, has_conversation: true })]);
  modeRow.app.handlers["agent.restartMode"] = () => mode("m", "saved");

  open("m");
  await modeRow.app.pickMenu("Codex · next");
  await waitFor(() => expect(railCallsTo(modeRow.app, "agent.restartMode")).toMatchObject([{ id: "m", engine: "codex" }]));
  expect(railCallsTo(modeRow.app, "agent.restartMode")).toHaveLength(1);
});

it("con1_no_other_engine_hides_the_submenu", async () => {
  const { app } = await mountWith([stoppedAgent()], enginesStatus([engineRow("claude-code", "Claude Code"), engineRow("codex", "Codex", { on: false })]), [exitedTerminal("a", 0)]);

  open("a");

  expect(app.menuLabels()).not.toContain(copy.continueOn);
  expect(app.menuLabels().some(label => label.startsWith(copy.continueOn))).toBe(false);
});

it("con2_an_exhausted_engine_is_disabled_with_its_reset_time", async () => {
  const soon = Math.floor(Date.now() / 1000) + 60;
  const rows = enginesStatus([engineRow("claude-code", "Claude Code"), engineRow("codex", "Codex", { limits: outLimit(soon) }), engineRow("opencode", "OpenCode", { limits: outLimit(0).map(limit => ({ ...limit, resets_at: 0 })) })], "opencode");
  const { app } = await mountWith([stoppedAgent()], rows, [exitedTerminal("a", 0)]);

  open("a");
  const entries = app.shownMenus.at(-1)?.items.find(item => item.label === copy.continueOn)?.children ?? [];
  const time = new Date(soon * 1000).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit", hourCycle: "h23" });

  expect(entries.map(item => [item.label, item.enabled])).toEqual([[`Codex · out until ${time}`, false], ["OpenCode · out", false]]);
});

it("con2_a_reset_on_another_day_names_the_weekday", async () => {
  const at = tomorrow();
  const rows = enginesStatus([engineRow("claude-code", "Claude Code"), engineRow("codex", "Codex", { limits: outLimit(at) })]);
  const { app } = await mountWith([stoppedAgent()], rows, [exitedTerminal("a", 0)]);

  open("a");
  const weekday = new Date(at * 1000).toLocaleDateString("en-GB", { weekday: "short" });

  expect(labelsOf(app)[0]).toMatch(new RegExp(`^Codex · out until ${weekday} \\d\\d:\\d\\d$`));
});

it("con2_a_disabled_entry_calls_nothing", async () => {
  const rows = enginesStatus([engineRow("claude-code", "Claude Code"), engineRow("codex", "Codex", { limits: outLimit(tomorrow()) })]);
  const { app } = await mountWith([stoppedAgent()], rows, [exitedTerminal("a", 0)]);

  open("a");
  const entry = app.shownMenus.at(-1)?.items.find(item => item.label === copy.continueOn)?.children?.[0];
  app.menuResolve?.(entry?.id ?? null);
  await new Promise(done => setTimeout(done, 0));

  expect(railCallsTo(app, "agent.pickUp")).toEqual([]);
});

it("con5_the_continue_on_text_holds_no_cost_or_count", async () => {
  const rows = enginesStatus([engineRow("claude-code", "Claude Code"), engineRow("codex", "Codex", { limits: outLimit(tomorrow()) }), engineRow("opencode", "OpenCode", { plan: "Pro $20", limits: outLimit(0).map(limit => ({ ...limit, out: false, resets_at: 5, remaining_pct: 37 })) })], "opencode");
  const { app } = await mountWith([stoppedAgent()], rows, [exitedTerminal("a", 0)]);

  open("a");

  expect(labelsOf(app).join("\n")).not.toMatch(/[$€£%]|\d+\s*(tokens|k\b)|\b\d+ left/i);
});

it("con1_engines_sit_in_their_own_band_after_the_machines", async () => {
  const worktree = { path: "/w/a", branch: "roundup/a", base: "main", adopted: false };
  const machines = [{ name: "studio", details: {}, reachable: true }];
  const tree = [agent("a", "done", "stopped", { engine: "claude-code", worktree, can_resume: true, has_conversation: true })];
  const { app } = await mountRail(tree, [exitedTerminal("a", 0)], undefined, undefined, { machines }, [], undefined, mocked => { mocked.handlers["engines.status"] = () => status; });

  await waitFor(() => expect(app.calls.some(call => call.method === "machine.list")).toBe(true));
  await new Promise(resolve => setTimeout(resolve, 20));
  open("a");

  const rows = app.shownMenus.at(-1)?.items.find(item => item.label === copy.continueOn)?.children ?? [];

  expect(rows.map(item => item.label.split(" · ")[0])).toEqual(["studio", "Codex", "OpenCode"]);
  const bands = rows.map(item => item.group);

  expect(bands[0]).not.toBe(bands[1]);
  expect(bands[1]).toBe(bands[2]);
});
