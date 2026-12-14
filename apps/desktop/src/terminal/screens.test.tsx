import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createRoot } from "solid-js";
import { createScreens, HIDDEN_RELEASE_MS, MAX_LIVE_EMULATORS } from "./screens";
import { connectFakeProject, fakeEmulators, subscribed } from "./paneHarness";
import { door, info, node } from "../testing/nodes";
import { createRailHandles } from "./railFlags";
import type { RailNode } from "@contracts/agent/RailNode";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";

beforeEach(() => { vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "requestAnimationFrame", "cancelAnimationFrame"] }); localStorage.clear(); });

afterEach(() => { vi.useRealTimers(); });

const mount = async (ids: string[], tree: RailNode[] = []) => {
  let terminals: TerminalInfo[] = ids.map(id => info(id));
  const { app, connected } = await connectFakeProject(tree, terminals);

  app.handlers["terminal.list"] = () => terminals;
  await connected.rail.refresh({ terminals: true });

  const { factory, made } = fakeEmulators();
  const all: { id: string; fake: NonNullable<ReturnType<typeof made.get>> }[] = [];

  const screens = createRoot(() => createScreens(connected, (id, copy) => {
    const emulator = factory(id, copy);
    const fake = made.get(id);

    if (fake) all.push({ id, fake });

    return emulator;
  }));

  const alive = (id?: string) => all.filter(entry => !entry.fake.disposed && (id === undefined || entry.id === id)).length;
  const set = async (next: TerminalInfo[]) => { terminals = next; await connected.rail.refresh({ terminals: true }); };

  return { app, connected, screens, alive, all, set, host: () => document.createElement("div") };
};

describe("U8892 terminal emulators are released", () => {
  it("u8892a_hidden_terminal_emulator_is_disposed_and_restored_on_show", async () => {
    const { app, screens, alive, all, host } = await mount(["t1"]);

    screens.show("t1", host());
    await subscribed(app, "t1");

    const snapshots = () => app.calls.filter(call => call.method === "terminal.snapshot").length;

    await vi.waitFor(() => expect(snapshots()).toBe(1));
    screens.hide("t1");
    vi.advanceTimersByTime(HIDDEN_RELEASE_MS - 1);
    screens.show("t1", host());
    screens.hide("t1");
    vi.advanceTimersByTime(HIDDEN_RELEASE_MS - 1);
    expect(alive("t1")).toBe(1);

    vi.advanceTimersByTime(1);
    expect(alive("t1")).toBe(0);

    screens.show("t1", host());
    await subscribed(app, "t1");
    expect(all.filter(entry => entry.id === "t1")).toHaveLength(2);
    expect(alive("t1")).toBe(1);
    await vi.waitFor(() => expect(snapshots()).toBe(2));
  });

  it("u8892b_exited_or_removed_terminal_emulator_is_disposed", async () => {
    const { app, screens, alive, set } = await mount(["t1", "t2", "t3"]);

    for (const id of ["t1", "t2", "t3"]) { screens.show(id, document.createElement("div")); await subscribed(app, id); }

    screens.hide("t1");
    await set([info("t1", { running: false, exit_code: 0 }), info("t2"), info("t3")]);
    expect(alive("t1")).toBe(0);

    await set([info("t1", { running: false, exit_code: 0 }), info("t3")]);
    expect(alive("t2")).toBe(0);
    expect(alive("t3")).toBe(1);
  });

  it("u8892g_a_hidden_terminal_keeps_its_emulator_and_screen_and_gives_up_only_its_drawing", async () => {
    const { app, screens, all, host } = await mount(["t1"]);

    screens.show("t1", host());
    await subscribed(app, "t1");
    screens.hide("t1");
    expect(all[0]?.fake.parked).toBe(true);

    screens.show("t1", host());
    expect(all[0]?.fake.parked).toBe(false);
    expect(all).toHaveLength(1);
  });

  it("u8892c_thirty_terminals_shown_in_turn_never_hold_more_than_the_cap", async () => {
    const ids = Array.from({ length: 30 }, (_, index) => `t${index}`);
    const { screens, alive } = await mount(ids);

    for (const id of ids) {
      screens.show(id, document.createElement("div"));
      expect(alive()).toBeLessThanOrEqual(MAX_LIVE_EMULATORS);
      screens.hide(id);
    }

    expect(alive()).toBe(MAX_LIVE_EMULATORS);
    expect(ids.slice(0, ids.length - MAX_LIVE_EMULATORS).every(id => alive(id) === 0)).toBe(true);
  });

  it("u8892f_a_released_emulator_leaves_nothing_watching_the_rail", async () => {
    const ids = Array.from({ length: 8 }, (_, index) => `t${index}`);
    const { app, connected, screens, set, host } = await mount(ids);
    const reads = vi.spyOn(connected.rail, "terminals");

    const readsOfOneRefresh = async () => {
      reads.mockClear();
      await set(ids.map(id => info(id)));

      return reads.mock.calls.length;
    };

    const release = async (id: string) => {
      screens.show(id, host());
      await subscribed(app, id);
      screens.hide(id);
      vi.advanceTimersByTime(HIDDEN_RELEASE_MS);
    };

    await release("t0");
    const afterOne = await readsOfOneRefresh();

    for (const id of ids.slice(1)) await release(id);

    expect(await readsOfOneRefresh()).toBe(afterOne);
  });
});

describe("U9840 terminal flags read from the node index", () => {
  it("u9840a_terminal_flags_read_from_the_node_index", async () => {
    const ids = Array.from({ length: 40 }, (_, at) => `t${at}`);
    const tree: RailNode[] = [...Array.from({ length: 163 }, (_, at) => node(`n${at}`)), ...ids.slice(3).map((id, at) => door(`d${at}`, "working", id, { terminal_id: id }))];
    const { app, connected, screens, set } = await mount(ids, tree);
    const nodes = vi.spyOn(connected.rail, "nodes", "get");
    const { handles } = createRoot(() => createRailHandles(connected.rail));

    screens.show("t0", document.createElement("div"));
    await subscribed(app, "t0");
    screens.viewing("t0", true);
    screens.show("t1", document.createElement("div"));
    await subscribed(app, "t1");
    screens.viewing("t1", false);
    screens.show("t2", document.createElement("div"));
    await subscribed(app, "t2");
    screens.viewing("t2", false);

    await vi.waitFor(() => expect(app.calls.filter(call => call.method === "terminal.snapshot")).toHaveLength(3));
    screens.hide("t2");
    await set(ids.map(id => id === "t2" ? info(id, { running: false, exit_code: 0 }) : info(id)));
    expect(screens.exited("t2")).toBe(true);
    app.emitOutput("t0", "a");
    app.emitOutput("t1", "b");
    app.emitOutput("t2", "c");
    await vi.waitFor(() => expect(screens.unseen("t1")).toBe(true));
    expect(screens.unseen("t0")).toBe(false);
    expect(screens.unseen("t2")).toBe(false);

    const topology = connected.rail.topology();

    for (const id of ["t3", "t39"]) expect(handles.claim(id)).toBe(topology.index.get(tree.find(each => "terminal_id" in each && each.terminal_id === id)!.id));

    expect(tree).toHaveLength(200);
    expect(handles.claim("t1")).toBeGreaterThanOrEqual(topology.nodes.length);

    nodes.mockClear();

    for (const id of ids) screens.exited(id);

    expect(nodes).not.toHaveBeenCalled();
    expect(ids.filter(id => screens.exited(id))).toEqual(["t2"]);
  });

  it("u9840b_a_closed_index_is_not_reused_for_a_live_terminal", async () => {
    const { app, screens, set } = await mount(["t1"]);

    screens.show("t1", document.createElement("div"));
    await subscribed(app, "t1");
    await set([info("t2")]);
    screens.show("t2", document.createElement("div"));
    await subscribed(app, "t2");
    screens.viewing("t2", false);

    const subscriptions = app.outputSubscriptions.length;

    app.emitOutput("t1", "late");
    expect(screens.unseen("t2")).toBe(false);
    expect(app.outputSubscriptions).toHaveLength(subscriptions);
  });
});
