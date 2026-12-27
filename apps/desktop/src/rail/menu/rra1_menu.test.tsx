import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import type { RailNode } from "@contracts/agent/RailNode";
import { afterEach, describe, expect, it, vi } from "vitest";
import { agent, door, mode, node, workstream, USER } from "../../testing/nodes";
import { openShelf, padOf } from "../../pads/padsFixture";
import { mountTodos, todo } from "../../todos/testHarness";
import { copy } from "../copy";
import { exitedTerminal, mountRail, railCallsTo, rowOf } from "../railFixture";
import { bandsOf, menuBands } from "./rraFixture";

afterEach(cleanup);

const more = (id: string) => within(rowOf(id)).getAllByRole("button", { name: copy.rowActions })[0] ?? document.body;

const open = (id: string) => fireEvent.contextMenu(rowOf(id), { clientX: 120, clientY: 80 });

const stoppedAt = { kind: "idle" as const, label: "", since: 0, finished: "0" };

const extension: RailNode = { id: "ext:/hum", name: "hum", parent: null, order: 0, kind: "extension", state: "running", health: null, panel: true };

const group = node("g", { kind: "group" });

const REST = [["Open in ›", "Copy link"], ["Rename", "Regenerate name", "Save as Mode…", "Settings ›"], ["Remove"]];

const agentRows = {
  working: [agent("a", "working", "busy", { has_conversation: true, can_save_as_mode: true })],
  idle: [agent("a", "idle", "ready", { has_conversation: true, can_save_as_mode: true })],
  needsYou: [agent("a", "needs-you", "asking", { has_conversation: true, can_save_as_mode: true })],
  failed: [agent("a", "error", "failed", { has_conversation: true, can_save_as_mode: true })],
  stopped: [agent("a", "done", "stopped", { has_conversation: true, can_resume: true, can_save_as_mode: true })],
};

const workstreamRows = {
  running: [door("a", "idle", "ready", { has_conversation: true }), agent("r1", "idle", "ready", { parent: "a", can_call_it_a_day: true }), agent("r2", "working", "busy", { parent: "a", order: 1, can_call_it_a_day: true }), agent("s1", "done", "stopped", { parent: "a", order: 2, has_conversation: true, can_pick_up: true })],
  stopped: [door("a", "done", "stopped", { has_conversation: true, can_resume: true }), agent("s1", "done", "stopped", { parent: "a", has_conversation: true, can_pick_up: true })],
  never: [workstream("a")],
};

const stopped = (...ids: string[]) => ids.map(id => exitedTerminal(id, 0));

const queued = async () => {
  const mounted = await mountRail([workstream("first"), workstream("a", { order: 1 })]);
  mounted.app.handlers["workstream.queue"] = () => ({ entries: ["first", "a"].map((id, index) => ({ workstream: id, start: { kind: "afterTodo" as const, todo: index + 1 } })) });
  await mounted.connected.queue.refresh();

  return mounted;
};

const WS_REST = [["Add ›", "Open in ›", "Copy link", "Share ›"], ["Rename", "Regenerate name", "Settings ›"], ["Remove"]];

const UNSTARTED_REST = [["Add ›", "Open in ›", "Share ›"], ["Settings ›"], ["Remove"]];

const PUT_AWAY = ["Settle", "Snooze ›"];

const MODE_REST = [["Open in ›", "Copy link"], ["Rename", "Settings ›"], ["Remove"]];

const cases: { name: string; mount: () => ReturnType<typeof mountRail>; expected: string[][]; row?: string }[] = [
  { name: "workstream running", mount: () => mountRail(workstreamRows.running, stopped("s1")), expected: [["Snooze ›", "Stop", "Restart", "Pick up 1 stopped Agent", "Call it a day for 2 Agents"], ...WS_REST] },
  { name: "workstream stopped", mount: () => mountRail(workstreamRows.stopped, stopped("a", "s1")), expected: [[...PUT_AWAY, "Resume", "Pick up 1 stopped Agent"], ...WS_REST] },
  { name: "workstream queued", mount: queued, expected: [["Snooze ›", "Start now", "Remove from queue"], ...UNSTARTED_REST] },
  { name: "workstream never started", mount: () => mountRail(workstreamRows.never), expected: [["Snooze ›", "Start"], ...UNSTARTED_REST] },
  { name: "agent working", mount: () => mountRail(agentRows.working), expected: [["Snooze ›", "Stop", "Restart"], ...REST] },
  { name: "agent idle", mount: () => mountRail(agentRows.idle), expected: [[...PUT_AWAY, "Stop", "Restart", "Hand off"], ...REST] },
  { name: "agent needs you", mount: () => mountRail(agentRows.needsYou), expected: [[...PUT_AWAY, "Stop", "Restart", "Hand off"], ...REST] },
  { name: "agent failed", mount: () => mountRail(agentRows.failed), expected: [[...PUT_AWAY, "Stop", "Restart"], ...REST] },
  { name: "agent stopped", mount: () => mountRail(agentRows.stopped, stopped("a")), expected: [[...PUT_AWAY, "Resume", "Pick up from its note"], ...REST] },
  { name: "mode running", mount: () => mountRail([mode("a", "p", { status: stoppedAt, has_conversation: true })]), expected: [["Snooze ›", "Stop", "Restart", "Hand off"], ...MODE_REST] },
  { name: "mode stopped", mount: () => mountRail([mode("a", "p", { status: stoppedAt, has_conversation: true })], stopped("a")), expected: [["Snooze ›", "Resume", "Pick up from its note"], ...MODE_REST] },
  { name: "group", mount: () => mountRail([group]), row: "g", expected: [["Snooze ›"], ["Open in ›"], ["Rename", "Settings ›"]] },
  { name: "extension", mount: () => mountRail([extension]), row: "Hum", expected: [["Open in ›"], ["Rename"]] },
];


const groupsOf = (app: { shownMenus: { items: { group?: string }[] }[] }) => (app.shownMenus.at(-1)?.items ?? []).map(item => Number(item.group));

describe("rra1 the Rail row menu", () => {
  it.each(cases)("rra1_each_row_state_has_the_table_menu: $name", async ({ mount, expected, row }) => {
    const { app } = await mount();

    open(row ?? "a");

    expect(menuBands(app)).toEqual(expected);
    const groups = bandsOf(app.shownMenus.at(-1)?.items ?? []).map(band => Number(band.group));
    expect(groups).toEqual([...groups].sort((left, right) => left - right));
    expect(new Set(groups).size).toBe(groups.length);
    expect((app.shownMenus.at(-1)?.items ?? []).every(item => item.enabled)).toBe(true);
  });

  it("rra1_empty_groups_draw_no_separator", async () => {
    const { app } = await mountRail([group]);

    open("g");

    const bands = bandsOf(app.shownMenus.at(-1)?.items ?? []);
    expect(bands.map(band => band.group)).toEqual(["1", "3", "4"]);
    expect(groupsOf(app)).toEqual([1, 3, 4, 4]);
  });

  it("rra1_groups_list_orders_every_surface", async () => {
    const { app } = await mountRail(workstreamRows.running, stopped("s1"));

    open("a");
    const rail = app.shownMenus.at(-1)?.items.map(item => [item.id, item.group]);

    expect(rail).toEqual([["snooze", "1"], ["stop", "1"], ["restart", "1"], ["pick-up", "1"], ["call-it-a-day", "1"], ["add", "3"], ["open-in", "3"], ["copy-menu", "3"], ["share-menu", "3"], ["rename", "4"], ["regenerate-name", "4"], ["settings", "4"], ["remove", "5"]]);

    const pad = await openShelf([padOf("notes", USER)]);
    fireEvent.contextMenu((await screen.findByText("notes")).closest("[data-shelf-row]") ?? document.body, { clientX: 120, clientY: 80 });
    await waitFor(() => expect(pad.app.shownMenus).toHaveLength(1));

    expect(pad.app.shownMenus[0]?.items.map(item => [item.id, item.group])).toEqual([["open", "0"], ["copy-link", "3"], ["rename", "4"], ["delete", "5"]]);
  });

  it("rra1_other_surfaces_keep_their_items", async () => {
    const owner = { kind: "agent" as const, id: "a", parent: null };
    const todos = await mountTodos([1, 2, 3].map(id => todo(id, { owner, creator: owner })), true, [agent("a", "idle", "ready"), agent("b", "idle", "ready", { order: 1 })]);
    const disclosure = document.querySelector<HTMLElement>('[data-shelf-group="a"] .shelf-group-control');

    if (disclosure?.getAttribute("aria-expanded") === "false") fireEvent.click(disclosure);
    fireEvent.contextMenu((await within(screen.getByRole("region", { name: copy.todos })).findByText("todo 2")).closest("[data-todo]") ?? document.body, { clientX: 120, clientY: 80 });
    await waitFor(() => expect(todos.app.shownMenus).toHaveLength(1));

    expect(todos.app.shownMenus[0]?.items.map(item => item.id)).toEqual(["open", "complete", "send", "copy-link", "rename", "assign", "move", "move-up", "move-down", "delete"]);
  });

  it("rra1_right_click_more_and_key_open_the_same_menu", async () => {
    const { app } = await mountRail(workstreamRows.running, stopped("s1"));
    const row = rowOf("a");
    vi.spyOn(more("a"), "getBoundingClientRect").mockReturnValue(new DOMRect(30, 40, 20, 20));
    vi.spyOn(row, "getBoundingClientRect").mockReturnValue(new DOMRect(10, 20, 200, 30));

    open("a");
    await app.closeMenu();
    fireEvent.click(more("a"));
    await waitFor(() => expect(app.shownMenus).toHaveLength(2));
    await app.closeMenu();
    row.focus();
    fireEvent.keyDown(row, { key: "F10", shiftKey: true });
    await waitFor(() => expect(app.shownMenus).toHaveLength(3));

    const [byRightClick, byMore, byKey] = app.shownMenus;
    const ids = (menu: typeof byKey) => menu?.items.map(item => item.id);
    expect(ids(byMore)).toEqual(ids(byRightClick));
    expect(ids(byKey)).toEqual(ids(byRightClick));
    expect([byRightClick?.x, byRightClick?.y]).toEqual([120, 80]);
    expect([byMore?.x, byMore?.y]).toEqual([30, 60]);
    expect([byKey?.x, byKey?.y]).toEqual([10, 50]);
  });

  it("rra1_more_opens_one_row_while_several_are_selected", async () => {
    const { app } = await mountRail([workstream("a"), workstream("b", { order: 1 }), workstream("c", { order: 2 })]);

    fireEvent.click(rowOf("a"), { metaKey: true });
    fireEvent.click(rowOf("b"), { metaKey: true });
    fireEvent.click(more("c"));
    await waitFor(() => expect(app.shownMenus).toHaveLength(1));

    const ids = app.shownMenus[0]?.items.map(item => item.id);
    expect(ids).toContain("remove");
    expect(ids).toContain("start");
    expect(ids).not.toContain("remove-selection");
    expect(ids).not.toContain("group");
  });

  it("rra1_shortcuts_show_and_still_act", async () => {
    const { app } = await mountRail([mode("m", "p", { status: stoppedAt, has_conversation: true }), agent("a", "idle", "ready")]);
    app.handlers["agent.restartMode"] = () => mode("m", "p", { status: stoppedAt, has_conversation: true });

    open("a");
    const items = app.shownMenus.at(-1)?.items ?? [];
    expect(items.find(item => item.id === "rename")?.shortcut).toBe("F2");
    expect(items.find(item => item.id === "remove")?.shortcut).toBe("⇧⌘⌫");
    await app.closeMenu();

    open("m");
    expect((app.shownMenus.at(-1)?.items ?? []).find(item => item.id === "restart")?.shortcut).toBe("R");
    await app.closeMenu();

    rowOf("m").focus();
    fireEvent.keyDown(rowOf("m"), { key: "r", code: "KeyR" });
    await waitFor(() => expect(railCallsTo(app, "agent.restartMode")).toHaveLength(1));

    rowOf("a").focus();
    fireEvent.keyDown(rowOf("a"), { key: "F2" });
    await waitFor(() => expect(document.activeElement?.tagName).toBe("INPUT"));
  });
});
