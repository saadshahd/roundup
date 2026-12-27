import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import { agent, door, mode, NOW, workstream } from "../testing/nodes";
import { answerPutAway } from "../testing/putAway";
import { raisesAttention } from "./attention";
import { copy } from "./copy";
import { returnTime, snoozeTimes } from "./later";
import { childBands, menuBands } from "./menu/rraFixture";
import { chooseAction, mountRail, railCallsTo, rowOf, settled } from "./railFixture";

afterEach(() => { cleanup(); vi.useRealTimers(); localStorage.clear(); });

const worktree = { path: "/w/a", branch: "roundup/a", base: "main", adopted: false };

const mount = async (tree: RailNode[]) => {
  const mounted = await mountRail(tree);
  answerPutAway(mounted.app);

  return mounted;
};

const openMenu = (id: string) => fireEvent.contextMenu(rowOf(id), { clientX: 120, clientY: 80 });

const row = (id: string) => document.querySelector(`.rail-row[data-id="${id}"]`);

const fold = () => document.querySelector<HTMLElement>('[data-id^="fold:settled:"]');

const moves = (app: Parameters<typeof railCallsTo>[0]) => app.calls.filter(call => call.method === "rail.setLater" || call.method === "rail.setSettled").map(call => call.params);

describe("put a row away", () => {
  it.each<[string, RailNode, string[]]>([
    ["idle Agent", agent("x", "idle", "ready"), [copy.settle, `${copy.snooze} ›`]],
    ["working Agent", agent("x", "working", "busy"), [`${copy.snooze} ›`]],
    ["never started Workstream", workstream("x", { attempt: null }), [`${copy.snooze} ›`]],
    ["settled Agent", agent("x", "idle", "ready", { settled: true }), [copy.bringBack, `${copy.snooze} ›`]],
    ["snoozed Agent", agent("x", "idle", "ready", { later: true }), [copy.bringBack, `${copy.snooze} ›`]],
  ])("rpa1_each_row_state_offers_settle_bring_back_and_snooze: %s", async (_name, node, expected) => {
    const { app } = await mount([node]);

    fold()?.click();

    if (node.later === true) fireEvent.click(screen.getByText(copy.laterHead));
    await settled();
    openMenu("x");

    expect(menuBands(app)[0]?.slice(0, expected.length)).toEqual(expected);
    expect(menuBands(app)[0]?.filter(label => label === copy.settle || label === copy.bringBack)).toEqual(expected.filter(label => label === copy.settle || label === copy.bringBack));
  });

  it("rpa2_a_settled_row_stands_in_its_fold_and_raises_nothing", async () => {
    const asking = agent("a", "needs-you", "x", { parent: "g" });
    const { app, rail } = await mount([workstream("g"), asking, agent("b", "working", "x", { parent: "g" })]);

    await chooseAction(app, "a", copy.settle);
    await settled();

    expect(row("a")).toBeNull();
    expect(fold()?.textContent).toContain(copy.foldLabel({ count: 1, group: "settled" }));
    expect(rowOf("g").getAttribute("data-kind")).not.toBe("needs-you");
    expect(rail.nodes.filter(raisesAttention).map(node => node.id)).not.toContain("a");
    expect(app.calls.filter(call => /^(agent|terminal)\.(send|write|stop|restart)|^message\.send/.test(call.method))).toEqual([]);
  });

  it("rpa4_settle_on_a_working_workstream_clears_its_ask_and_leaves_it", async () => {
    const { app, rail } = await mount([door("g", "needs-you", "x"), agent("a", "working", "x", { parent: "g" })]);

    await chooseAction(app, "g", copy.settle);
    await settled();

    expect(row("g")).not.toBeNull();
    expect(rail.nodes.filter(node => rail.dismissed(node)).map(node => node.id)).toEqual(["g"]);
    expect(moves(app)).toEqual([]);
  });

  it("rpa4_settle_on_a_mode_only_clears_its_error", async () => {
    const { app, rail } = await mount([mode("m", "p", { status: { kind: "error", label: "boom", since: NOW, finished: "0" } })]);

    await chooseAction(app, "m", copy.settle);
    await settled();

    expect(row("m")).not.toBeNull();
    expect(rail.nodes.filter(node => rail.dismissed(node)).map(node => node.id)).toEqual(["m"]);
    expect(moves(app)).toEqual([]);
  });

  it("rpa5_the_snooze_choices_give_their_times_and_sunday_shows_three", () => {
    const wednesday = new Date(2026, 11, 23, 15, 30).getTime();

    expect(snoozeTimes(wednesday).map(time => [time.label, time.until])).toEqual([
      [copy.snoozeHour, wednesday + 3_600_000],
      [copy.snoozeTomorrow, new Date(2026, 11, 24, 9).getTime()],
      [copy.snoozeMonday, new Date(2026, 11, 28, 9).getTime()],
      [copy.snoozeOpen, null],
    ]);
    expect(snoozeTimes(new Date(2026, 11, 27, 15).getTime()).map(time => time.label)).toEqual([copy.snoozeHour, copy.snoozeTomorrow, copy.snoozeOpen]);
  });

  it("rpa6_a_snoozed_row_shows_its_time_and_returns_with_an_unread_dot", async () => {
    const until = Date.now() + 40 * 86_400_000;
    await mount([agent("a", "idle", "ready", { later: true, later_until: until }), agent("b", "idle", "ready", { returned_at: Date.now(), order: 1 })]);

    fireEvent.click(screen.getByText(copy.laterHead));
    await settled();

    expect(rowOf("a").textContent).toContain(returnTime(until, Date.now()));
    await waitFor(() => expect(screen.getByRole("img", { name: copy.backFromLater })).toBeTruthy());
    fireEvent.click(rowOf("b"));
    await waitFor(() => expect(screen.queryByRole("img", { name: copy.backFromLater })).toBeNull());
  });

  it("rpa7_undo_and_redo_put_a_row_back_and_the_button_shows_for_five_seconds", async () => {
    const { app, connected } = await mount([agent("a", "idle", "ready"), agent("b", "idle", "ready", { order: 1 })]);

    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    openMenu("a");
    void app.pickMenu(copy.snoozeOpen);
    await vi.advanceTimersByTimeAsync(100);

    expect(screen.getByRole("button", { name: new RegExp(copy.undo) })).toBeTruthy();
    await vi.advanceTimersByTimeAsync(5000);
    expect(screen.queryByRole("button", { name: new RegExp(`^${copy.undo}`) })).toBeNull();

    await connected.drafts.undo.undo("rail");
    await connected.drafts.undo.redo("rail");

    expect(moves(app)).toEqual([
      { ids: ["a"], later: true, until: null },
      { ids: ["a"], later: false, until: null },
      { ids: ["a"], later: true, until: null },
    ]);
  });

  it("rpa7_undoing_a_snooze_from_the_settled_fold_settles_the_row_again", async () => {
    const { app } = await mount([agent("a", "idle", "ready", { settled: true }), agent("b", "idle", "ready", { order: 1 })]);

    fold()?.click();
    await settled();
    openMenu("a");
    await app.pickMenu(copy.snoozeOpen);
    await settled();
    fireEvent.click(screen.getByRole("button", { name: new RegExp(`^${copy.undo}`) }));

    await waitFor(() => expect(moves(app).at(-1)).toEqual({ ids: ["a"], settled: true }));
  });

  it("rpa8_s_settles_the_focused_row_and_moves_focus_on", async () => {
    const { app } = await mount([agent("a", "idle", "ready"), agent("b", "idle", "ready", { order: 1 })]);

    rowOf("a").focus();
    fireEvent.keyDown(rowOf("a"), { key: "s", code: "KeyS" });

    await waitFor(() => expect(moves(app)).toEqual([{ ids: ["a"], settled: true }]));
    await waitFor(() => expect(document.activeElement).toBe(rowOf("b")));
  });
});

describe("copy and continue on", () => {
  const full = () => agent("a", "idle", "ready", { worktree: { ...worktree }, has_conversation: true, conversation: "session-1" });

  it("rra7_copy_holds_what_the_row_has_and_copies_exactly_that", async () => {
    const { app } = await mount([full(), agent("bare", "idle", "ready", { order: 1 })]);

    openMenu("a");
    expect(childBands(app, copy.copyMenu)).toEqual([[copy.copyLinkWord], [copy.copyBranch, copy.copyPath], [copy.copySession]]);

    for (const [at, label] of [copy.copyBranch, copy.copyPath, copy.copySession].entries()) {
      openMenu("a");
      await app.pickMenu(label);
      await waitFor(() => expect(app.clipboardWrites).toHaveLength(at + 1));
    }

    expect(app.clipboardWrites).toEqual(["roundup/a", "/w/a", "session-1"]);
    await waitFor(() => expect(rowOf("a").textContent).toContain(copy.copied));
    openMenu("bare");
    expect(menuBands(app)[1]).toContain(copy.copyLink);
    expect(menuBands(app)[1]).not.toContain(`${copy.copyMenu} ›`);
  });

  it("rra8_continue_on_names_the_machines_and_says_moving_then_on", async () => {
    let answer = () => {};

    const { app } = await mountRail([full()], [], undefined, undefined, { machines: [{ name: "box", details: {}, reachable: true }] });
    app.handlers["agent.move"] = () => new Promise(resolve => { answer = () => resolve(full()); });

    await waitFor(() => { openMenu("a"); expect(menuBands(app)[2]).toContain(`${copy.continueOn} box`); });
    await app.pickMenu(`${copy.continueOn} box`);

    await waitFor(() => expect(rowOf("a").textContent).toContain(copy.moving));
    expect(rowOf("a").textContent).not.toContain(copy.onMachine("box"));
    answer();
    await waitFor(() => expect(rowOf("a").textContent).toContain(copy.onMachine("box")));
    expect(railCallsTo(app, "agent.move")).toEqual([{ id: "a", machine: "box" }]);
  });
});
