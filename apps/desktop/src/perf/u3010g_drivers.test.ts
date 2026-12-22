import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createRoot, createSignal, flush, untrack } from "solid-js";
import type { RailNode } from "@contracts/agent/RailNode";
import { cleanup } from "@solidjs/testing-library";
import { mountTodos } from "../todos/testHarness";
import { createReducedMotion } from "../app/reducedMotion";
import { buildReport } from "./frames";
import { expandFixtureTodos, createPreferenceObserver, domLayers, fixtureTodos, everyTwoSeconds, glyphsCycle, layersCycle, pointerReorder, todosCycle } from "./frame_run";
import type { Layers } from "./frame_run";
import { bounded, writeInChunks } from "./run";
import { prepareFixture } from "./fixture";
import { createFakeApp } from "../testing/fakeApp";
import { todoHandlers, padHandlers } from "../testing/stores";
import { agent, doorOf, info, workstream } from "../testing/nodes";

const clock = { sleep: (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms)) };

const SAMPLE_MS = 60_000;

beforeEach(() => vi.useFakeTimers());

afterEach(() => { cleanup(); vi.useRealTimers(); });

const layers = (log: [number, string][], missing?: keyof Layers): Layers => {
  const press = (name: keyof Layers) => () => {
    log.push([Date.now(), name]);

    return name !== missing;
  };

  return { openDrawer: press("openDrawer"), closeDrawer: press("closeDrawer"), escapeDrawer: press("escapeDrawer"), toggleShelf: press("toggleShelf"), keyShelf: press("keyShelf"), settled: async (_panel, action) => await action(), halfway: async (_panel, action) => await action() };
};

const fixtureApp = (prefix: string) => {
  const app = createFakeApp();
  const tree: RailNode[] = [workstream(`${prefix}-home`)];
  const store = { todos: [] };
  const pads = { pads: [], history: [] };

  Object.assign(app.handlers, todoHandlers(store, () => {}), padHandlers(pads, () => {}));
  app.handlers["rail.tree"] = () => structuredClone(tree);
  app.handlers["rail.rename"] = ({ id, name }) => {
    const found = tree.find(row => row.id === id)!;

    found.name = name;

    return found;
  };

  app.handlers["rail.createWorkstream"] = ({ name, parent }) => {
    const row = workstream(`${prefix}-${tree.length}`, { name, parent });

    tree.push(row);

    return row;
  };

  app.handlers["agent.spawn"] = ({ name, parent }) => {
    const row = agent(`${prefix}-${tree.length}`, "idle", "idle", { name: name ?? "stand-in", parent });

    tree.push(row);

    return row;
  };

  app.handlers["agent.signal"] = ({ id, payload }) => {
    const row = doorOf(tree.find(row => row.id === id))!;

    row.status = { kind: payload.hook_event_name === "UserPromptSubmit" ? "working" : "idle", label: "fixture", since: 0, finished: "0" };

    return null;
  };

  app.handlers["terminal.list"] = () => [info("shell")];

  return app;
};

describe("u3010g the frame recorder drives every workload", () => {
  it("u3010d_the_recorder_observes_the_app_preference_without_owning_it", () => {
    const listeners = new Set<(change: { matches: boolean }) => void>();
    const journal: import("./frames").PreferenceAction[] = [];
    let phase: import("./frames").PreferenceAction["phase"] = "warmup";
    let at = 12;

    const movement = vi.fn(() => ({
      movement: { panel: "drawer" as const, target: "todo-open", action_at_ms: 20, from: 1512, destination: 952, observed: 1200, progress: 312 / 560 },
      glyphs: [{ target: "fixture-agent", transform: "matrix(-1, 0, 0, -1, 0, 0)", degrees: 180 }],
      todos: { action_at_ms: 21, action: "reorder" as const, targets: [4, 1], rows: [{ target: 4, transform: "matrix(1, 0, 0, 1, 0, 16)", from: "translate(0px, 32px)", to: "none", x: 1200, y: 300, progress: 0.5 }] },
    }));

    const [reduced, dispose] = createRoot(dispose => [createReducedMotion(() => ({
      matches: false,
      addEventListener: (_type, listener) => { listeners.add(listener); },
      removeEventListener: (_type, listener) => { listeners.delete(listener); },
    })), dispose] as const);

    // The browser delivers a media change outside any owner; the update it causes settles before the next one.
    const deliver = (matches: boolean) => {
      for (const listener of listeners) listener({ matches });
      flush();
    };

    const stop = createPreferenceObserver(reduced, () => at, () => phase, journal, movement);

    flush();
    expect(listeners.size).toBe(1);
    expect(movement).not.toHaveBeenCalled();
    phase = "sample";
    at = 23;
    deliver(true);
    expect(journal).toEqual([
      { at_ms: 12, reduced: false, phase: "warmup" },
      { at_ms: 23, reduced: true, phase: "sample", movement: { panel: "drawer", target: "todo-open", action_at_ms: 20, from: 1512, destination: 952, observed: 1200, progress: 312 / 560 }, glyphs: [{ target: "fixture-agent", transform: "matrix(-1, 0, 0, -1, 0, 0)", degrees: 180 }], todos: { action_at_ms: 21, action: "reorder", targets: [4, 1], rows: [{ target: 4, transform: "matrix(1, 0, 0, 1, 0, 16)", from: "translate(0px, 32px)", to: "none", x: 1200, y: 300, progress: 0.5 }] } },
    ]);
    expect(movement).toHaveBeenCalledTimes(1);
    phase = "after-actions";

    deliver(false);
    expect(movement).toHaveBeenCalledTimes(1);
    expect(journal.at(-1)).toEqual({ at_ms: 23, reduced: false, phase: "after-actions" });
    stop();

    deliver(true);
    expect(untrack(reduced)).toBe(true);
    expect(journal).toHaveLength(3);
    expect(listeners.size).toBe(1);
    dispose();
    expect(listeners.size).toBe(0);
  });

  it("u3010d_a_live_switch_retains_only_the_preceding_frame_of_its_source_value", () => {
    const [reduced, change] = createSignal(false);
    const journal: import("./frames").PreferenceAction[] = [];
    let at = 0;

    const previous = { at_ms: 9, reduced: false, glyphs: [{ target: "fixture-agent", transform: "matrix(-1, 0.1, -0.1, -1, 0, 0)", degrees: 174 }] };

    const stop = createPreferenceObserver(reduced, () => at, () => "sample", journal, () => ({
      glyphs: [{ target: "fixture-agent", transform: "matrix(-1, -0.1, 0.1, -1, 0, 0)", degrees: 186 }],
    }), { afterUpdate: () => {}, read: () => "settled", previousFrame: () => previous });

    flush();

    at = 10;
    change(true);
    flush();
    expect(journal.at(-1)).toMatchObject({ previous_frame: previous, glyphs: [{ degrees: 186 }] });
    // No frame has observed the enabled source; the old disabled frame cannot
    // stand for the immediately preceding movement when disabling again.
    change(false);
    flush();
    expect(journal.at(-1)).not.toHaveProperty("previous_frame");
    at = 11;
    change(true);
    flush();
    expect(journal.at(-1)).not.toHaveProperty("previous_frame");
    stop();
  });

  it("u3010d_a_live_switch_records_its_result_after_the_app_update", () => {
    const [reduced, change] = createSignal(false);
    const journal: import("./frames").PreferenceAction[] = [];
    const tasks: (() => void)[] = [];
    let at = 10;
    let result: "moving" | "settled" = "moving";

    const stop = createPreferenceObserver(reduced, () => at, () => "sample", journal, () => ({}), {
      afterUpdate: callback => { tasks.push(callback); },
      read: () => result,
    });

    flush();

    change(true);
    flush();
    expect(journal.at(-1)?.settlement).toEqual({ status: "pending" });
    result = "settled";
    at = 11;
    tasks.shift()!();
    expect(journal.at(-1)?.settlement).toEqual({ status: "settled", at_ms: 11 });
    stop();
  });

  it.each(["superseded", "disposed"] as const)("u3010d_a_pending_switch_cannot_claim_completion_after_it_is_%s", reason => {
    const [reduced, change] = createSignal(false);
    const journal: import("./frames").PreferenceAction[] = [];
    const tasks: (() => void)[] = [];

    const stop = createPreferenceObserver(reduced, () => 10, () => "sample", journal, () => ({}), {
      afterUpdate: callback => { tasks.push(callback); },
      read: () => "settled",
    });

    flush();

    change(true);
    flush();
    const entry = journal.at(-1)!;

    if (reason === "superseded") { change(false); flush(); }
    else stop();
    tasks.shift()!();
    expect(entry.settlement).toEqual({ status: reason });
    expect(untrack(reduced)).toBe(reason === "disposed");
    stop();
  });

  it("u3010g_an_incompatible_project_is_refused_before_fixture_writes", async () => {
    const app = createFakeApp();

    app.handlers["rail.tree"] = () => [workstream("ours"), workstream("other")];

    await expect(prepareFixture(app, "/temporary", "shell")).rejects.toThrow("isolated");
    expect(app.calls.every(call => ["rail.tree", "todo.list", "pad.list"].includes(call.method))).toBe(true);
  });

  it("u3010g_the_fixture_is_nested_owned_and_independent_of_allocated_ids", async () => {
    const app = fixtureApp("base");
    const fixture = await prepareFixture(app, "/temporary", "shell");
    const other = await prepareFixture(fixtureApp("head"), "/other", "shell");
    const rows = await app.rpc("todo.list", null);
    const rail = await app.rpc("rail.tree", null);

    expect(rows).toHaveLength(8);
    expect(rows.every(row => !row.done && row.home === "base-home")).toBe(true);
    expect(rows.slice(0, 4).map(row => row.owner?.kind)).toEqual(["user", "user", "user", "user"]);
    expect(rows.slice(4).every(row => row.owner?.id === fixture.rail.find(node => node.name === "token-rotation")?.id)).toBe(true);
    expect(rows.map(row => row.blockers)).toEqual([[], [1], [2], [], [], [5], [6], []]);
    expect(rail).toHaveLength(40);
    expect(rail.filter(row => doorOf(row)?.status?.kind === "working")).toHaveLength(10);
    expect(await app.rpc("pad.list", null)).toHaveLength(4);
    expect(other.bytes).toBe(fixture.bytes);
    expect(other.sha256).toBe(fixture.sha256);
    expect(other.rail).not.toEqual(fixture.rail);
  });

  it.each(["complete", "missing"] as const)("u3010g_setup_requires_the_unfolded_fixture_through_its_existing_controls (%s)", async setup => {
    vi.useRealTimers();
    const app = fixtureApp("disclosures");
    const fixture = await prepareFixture(app, "/temporary", "shell");
    const rows = await app.rpc("todo.list", null);
    const mounted = await mountTodos((setup === "missing" ? rows.slice(0, 7) : rows).map(row => ({ ...row, body: "" })), true, await app.rpc("rail.tree", null));

    try {
      const target = document.querySelector<HTMLElement>('[data-group-toggle="1"]')!;

      if (target.getAttribute("aria-expanded") === "true") target.click();
      const callsBefore = mounted.app.calls.length;

      if (setup === "missing") {
        vi.useFakeTimers();
        const outcome = expandFixtureTodos(fixture).catch((failure: Error) => failure.message);

        await vi.advanceTimersByTimeAsync(10_000);
        expect(await outcome).toBe("all eight unfolded fixture Todos did not appear within 10000 ms");
      } else await expandFixtureTodos(fixture);

      expect([1, 2, 5, 6].map(id => document.querySelector(`[data-group-toggle="${id}"]`)?.getAttribute("aria-expanded"))).toEqual(["true", "true", "true", "true"]);
      expect(mounted.app.calls.slice(callsBefore)).toEqual([]);
    } finally {
      mounted.unmount();
    }
  });

  it("u3010g_an_acknowledged_but_unapplied_fixture_write_is_refused", async () => {
    const app = fixtureApp("bad");

    app.handlers["todo.move"] = ({ id }) => app.rpc("todo.get", { id });

    await expect(prepareFixture(app, "/temporary", "shell")).rejects.toThrow("readback differs");
  });

  it("u3010g_a_large_report_reaches_the_terminal_whole_and_in_order", async () => {
    const bytes = Uint8Array.from({ length: 20_000 }, (_, at) => at % 251);
    const seen: Uint8Array[] = [];

    await writeInChunks(bytes, async (chunk) => { seen.push(chunk); });

    expect(seen.length).toBeGreaterThan(1);
    expect(Uint8Array.from(seen.flatMap((chunk) => [...chunk]))).toEqual(bytes);
  });

  it("u3010g_layers_perform_the_drawer_and_shelf_sequence_every_two_seconds", async () => {
    const log: [number, string][] = [];
    const start = Date.now();
    const run = everyTwoSeconds(clock, layersCycle(layers(log)));

    await vi.advanceTimersByTimeAsync(SAMPLE_MS);

    expect(await run).toEqual({ performed: 30, completed: true });

    const at = (name: string) => log.flatMap(([time, action]) => (action === name ? [time - start] : []));

    expect(at("escapeDrawer")).toHaveLength(15);
    expect(at("toggleShelf")).toHaveLength(45);
    expect(at("keyShelf")).toHaveLength(15);
    const starts = log.filter((_, index) => index % 4 === 0);

    expect(starts.slice(0, 3).map(([time, action]) => [time - start, action])).toEqual([[0, "openDrawer"], [2000, "toggleShelf"], [4000, "openDrawer"]]);
    expect(log.slice(0, 4).map(([, action]) => action)).toEqual(["openDrawer", "closeDrawer", "openDrawer", "escapeDrawer"]);
  });

  it.each([0, 1])("u3010g_layers_wait_for_observed_displacement_before_reversing (%s)", async index => {
    const log: [number, string][] = [];
    let release: (done: boolean) => void = () => {};

    const controls = layers(log);
    controls.halfway = async (_panel, action) => await action() && await new Promise<boolean>(resolve => { release = resolve; });
    const run = layersCycle(controls)(index);

    // Time alone cannot authorize a reversal: the geometry observer owns readiness.
    await vi.advanceTimersByTimeAsync(399);
    expect(log).toHaveLength(1);
    release(true);
    await vi.advanceTimersByTimeAsync(0);
    expect(log).toHaveLength(2);
    release(true);
    await vi.advanceTimersByTimeAsync(0);
    expect(log).toHaveLength(3);
    release(false);
    expect(await run).toBe(false);
    expect(log).toHaveLength(3);
  });

  it.each([0, 1])("u3010d_layers_continue_on_the_live_reduced_source_after_a_switch (%s)", async index => {
    const log: [number, string][] = [];
    const controls = layers(log);
    let reduced = false;
    let release: (done: boolean) => void = () => {};

    controls.halfway = async (_panel, action) => await action() && await new Promise<boolean>(resolve => { release = resolve; });
    controls.settled = async (_panel, action) => await action();
    const halfway = vi.spyOn(controls, "halfway");
    const settled = vi.spyOn(controls, "settled");
    const run = layersCycle(controls, () => reduced)(index);

    await vi.advanceTimersByTimeAsync(0);
    expect(log).toHaveLength(1);
    reduced = true;
    release(true);
    await vi.advanceTimersByTimeAsync(0);
    expect(log).toHaveLength(4);
    expect(await run).toBe(true);
    expect(halfway).toHaveBeenCalledTimes(1);
    expect(settled).toHaveBeenCalledTimes(2);
    expect(log.map(([, action]) => action)).toEqual(index === 0
      ? ["openDrawer", "closeDrawer", "openDrawer", "escapeDrawer"]
      : ["toggleShelf", "toggleShelf", "toggleShelf", "keyShelf"]);
  });

  it.each([0, 1])("u3010d_a_missing_reduced_settlement_stops_the_layer_sequence (%s)", async index => {
    const log: [number, string][] = [];
    const controls = layers(log);

    controls.settled = async (_panel, action) => {
      await action();

      return false;
    };

    expect(await layersCycle(controls, () => true)(index)).toBe(false);
    expect(log.map(([, action]) => action)).toEqual([index === 0 ? "openDrawer" : "toggleShelf"]);
  });

  it("u3010g_todos_cycle_one_structural_action_every_two_seconds", async () => {
    const app = fixtureApp("repeat");
    const fixture = await prepareFixture(app, "/temporary", "shell");
    const initial = await app.rpc("todo.list", null);
    const journal: import("./frames").TodoAction[] = [];

    const controls = fixtureTodos(app, fixture, {
      toggleFold: async () => true,
      reorder: async (id, before) => {
        await app.rpc("todo.reorder", { id, before });

        return true;
      },
    }, journal);

    const run = everyTwoSeconds(clock, todosCycle(controls));

    await vi.advanceTimersByTimeAsync(SAMPLE_MS);
    expect(await run).toEqual({ performed: 30, completed: true });
    expect(journal.map(row => row.action)).toEqual(Array.from({ length: 30 }, (_, index) => ["insert", "complete", "fold", "reorder"][index % 4]));
    expect(journal.every(row => row.completed)).toBe(true);
    const actual = await app.rpc("todo.list", null);

    expect(actual.filter(row => fixture.todos.some(target => target.id === row.id)).toSorted((a, b) => a.id - b.id)).toEqual(initial);
    expect(actual).toHaveLength(9);
    expect(actual.filter(row => row.done)).toHaveLength(1);
    expect(journal.flatMap(row => row.action === "reorder" ? [row.targets] : [])).toEqual([[4, 1], [8, 5], [4, 1], [8, 5], [4, 1], [8, 5], [4, 1]]);
  });

  it("u3010g_todo_action_times_bound_the_acknowledged_mutation", async () => {
    const app = fixtureApp("action-times");
    const fixture = await prepareFixture(app, "/temporary", "shell");
    const journal: import("./frames").TodoAction[] = [];
    const controls = fixtureTodos(app, fixture, { toggleFold: async () => true, reorder: async () => true }, journal);
    const move = app.handlers["todo.move"]!;
    let release: () => void = () => {};

    app.handlers["todo.move"] = async params => {
      await new Promise<void>(resolve => { release = resolve; });

      return move(params);
    };

    const started = performance.now();
    const action = controls.create();

    await vi.advanceTimersByTimeAsync(75);
    expect(journal[0]).toMatchObject({ action: "insert", at_ms: started, completed_at_ms: null, completed: false });
    release();
    expect(await action).toBe(true);
    expect(journal[0]).toMatchObject({ completed_at_ms: started + 75, completed: true });
    expect((await app.rpc("todo.get", { id: journal[0]!.targets[0]! })).home).toBe(fixture.home);
  });

  it("u3010g_synthetic_pointer_events_cannot_complete_the_native_reorder_phase", async () => {
    const run = pointerReorder(4);

    window.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true, button: 0 }));
    window.dispatchEvent(new MouseEvent("pointerup", { bubbles: true, button: 0 }));
    await vi.advanceTimersByTimeAsync(1000);

    expect(await run).toBe(false);
  });

  it.each(["escapeDrawer", "toggleShelf", "keyShelf"] as const)("u3010g_synthetic_layer_input_cannot_complete_an_observed_action (%s)", async action => {
    const drawer = document.createElement("div");
    const close = document.createElement("button");

    drawer.className = "drawer";
    drawer.dataset.open = "false";
    close.className = "close";
    drawer.append(close);
    const root = document.createElement("div");
    const shelf = document.createElement("div");
    const tab = document.createElement("button");

    root.dataset.layoutRoot = "";
    root.dataset.shelf = "open";
    shelf.className = "shelf";
    tab.className = "shelf-tab";
    tab.dataset.selected = "";
    root.append(drawer, shelf, tab);
    document.body.append(root);
    const journal: import("./frames").LayerAction[] = [];

    try {
      const controls = domLayers(journal);
      const outcome = controls[action]();

      close.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 }));
      close.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      tab.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: action === "keyShelf" ? 0 : 1 }));
      await vi.advanceTimersByTimeAsync(1000);
      expect(await outcome).toBe(false);
    } finally {
      root.remove();
    }
  });

  it.each([
    { action: "openDrawer", applied: false }, { action: "openDrawer", applied: true },
    { action: "toggleShelf", applied: false }, { action: "toggleShelf", applied: true },
  ] as const)("u3010g_a_pointer_activation_requires_its_layer_owner (%j)", async ({ action, applied }) => {
    vi.useRealTimers();
    const root = document.createElement("div");

    root.dataset.layoutRoot = "";
    root.dataset.shelf = "open";
    root.innerHTML = '<aside class="drawer" data-open="false"></aside><section class="shelf"><div data-todo="1"><button class="todo-row-button"></button></div></section><button class="shelf-tab" data-selected></button>';
    document.body.append(root);
    let activate: (event: Event) => void = () => {};

    const controls = domLayers([], (_type, listener) => {
      activate = listener;

      return () => {};
    });

    const target = root.querySelector(action === "openDrawer" ? '.todo-row-button' : '.shelf-tab')!;

    try {
      const run = controls[action]();

      const event: MouseEvent = Object.create(MouseEvent.prototype, {
        isTrusted: { value: true }, target: { value: target }, detail: { value: 1 },
      });

      activate(event);

      if (applied) {
        if (action === "openDrawer") root.querySelector<HTMLElement>(".drawer")!.dataset.open = "true";
        else root.dataset.shelf = "closed";
      }

      expect(await run).toBe(applied);
    } finally {
      root.remove();
    }
  });

  it.each([
    { applied: false, trusted: true, button: 0, x: 0.5, completed: false },
    { applied: true, trusted: true, button: 0, x: 0.5, completed: true },
    { applied: true, trusted: false, button: 0, x: 0.5, completed: false },
    { applied: true, trusted: true, button: 2, x: 0.5, completed: false },
    { applied: true, trusted: true, button: 0, x: 2, completed: false },
  ])("u3010g_the_drawer_hairline_phase_requires_the_existing_close_owner (%j)", async ({ applied, trusted, button, x, completed }) => {
    vi.useRealTimers();
    const root = document.createElement("div");
    const drawer = document.createElement("aside");

    drawer.className = "drawer";
    drawer.dataset.open = "true";
    root.dataset.layoutRoot = "";
    root.append(drawer);
    document.body.append(root);
    const callbacks: ((event: Event) => void)[] = [];

    const run = domLayers([], (_type, handler) => {
      callbacks.push(handler);

      return () => {};
    }).closeDrawer();

    try {
      expect(callbacks).toHaveLength(1);

      // Deliver the native input at the event seam; the existing owner's
      // subsequent state change determines whether this phase completed.
      const event: MouseEvent = Object.create(MouseEvent.prototype, {
        isTrusted: { value: trusted }, target: { value: drawer },
        button: { value: button }, clientX: { value: x },
      });

      drawer.style.borderLeft = "1px solid black";
      callbacks[0]!(event);

      if (applied) drawer.dataset.open = "false";

      expect(await run).toBe(completed);
    } finally {
      root.remove();
    }
  });

  it("u3010g_an_unapplied_pointer_reorder_is_not_completed", async () => {
    const app = fixtureApp("no-order");
    const fixture = await prepareFixture(app, "/temporary", "shell");
    const journal: import("./frames").TodoAction[] = [];
    const controls = fixtureTodos(app, fixture, { toggleFold: async () => true, reorder: async () => true }, journal);

    await controls.create();
    expect(await controls.reorder(4, 1)).toBe(false);
    expect(journal.at(-1)).toMatchObject({ action: "reorder", targets: [4, 1], completed: false });
  });

  it("u3010g_an_unapplied_todo_action_is_not_completed", async () => {
    const app = fixtureApp("unapplied");
    const fixture = await prepareFixture(app, "/temporary", "shell");
    const journal: import("./frames").TodoAction[] = [];
    const controls = fixtureTodos(app, fixture, { toggleFold: async () => true, reorder: async () => true }, journal);

    expect(await controls.create()).toBe(true);
    app.handlers["todo.complete"] = ({ id }) => app.rpc("todo.get", { id });
    const open = await controls.open();

    expect(await controls.complete(open.at(-1)!)).toBe(false);
    expect(journal.at(-1)).toMatchObject({ action: "complete", completed: false });
  });

  it("u3010g_glyphs_need_ten_working_glyphs", async () => {
    expect(await glyphsCycle(() => 9)()).toBe(false);
    expect(await glyphsCycle(() => 10)()).toBe(true);
  });

  it("u3010g_a_missing_target_leaves_the_run_invalid", async () => {
    const run = everyTwoSeconds(clock, layersCycle(layers([], "closeDrawer")));

    await vi.advanceTimersByTimeAsync(SAMPLE_MS);

    const { performed, completed } = await run;

    const report = buildReport({
      workload: "layers", hz: 60, engine: "chromium", timerResolutionMs: 0.1, userAgent: "test",
      sample: Array(600).fill(16.7), idle: Array(300).fill(16.7), hidden: false, completed: true, actionsDone: completed,
    });

    expect(performed).toBe(0);
    expect(report).toMatchObject({ verdict: "invalid", exit: 2 });
    expect(report.invalid).toContain("the workload's actions did not complete");
  });

  it.each(["before", "during"] as const)("u3010g_fixture_loss_stops_actions_and_cannot_pass (%s)", async when => {
    let working = when === "before" ? 9 : 10;
    const log: [number, string][] = [];
    const controls = layers(log);

    controls.escapeDrawer = () => {
      log.push([Date.now(), "escapeDrawer"]);
      working = 9;

      return true;
    };

    const run = everyTwoSeconds(clock, layersCycle(controls), () => working >= 10);

    await vi.advanceTimersByTimeAsync(SAMPLE_MS);
    const actions = await run;

    const report = buildReport({
      workload: "layers", hz: 60, engine: "chromium", timerResolutionMs: 0.1, userAgent: "test",
      sample: Array(600).fill(16.7), idle: Array(300).fill(16.7), hidden: false, completed: true, actionsDone: actions.completed,
    });

    expect(actions).toEqual({ performed: 0, completed: false });
    expect(log.map(([, action]) => action)).toEqual(when === "before" ? [] : ["openDrawer", "closeDrawer", "openDrawer", "escapeDrawer"]);
    expect(report).toMatchObject({ verdict: "invalid", exit: 2 });
  });

  it("u3010g_a_setup_that_never_answers_ends_in_an_error_naming_it", async () => {
    const outcome = bounded(new Promise<never>(() => {}), 5_000, "the glyphs setup").catch((failure: Error) => failure.message);

    await vi.advanceTimersByTimeAsync(5_000);

    expect(await outcome).toBe("the glyphs setup did not finish within 5000 ms");
  });
});
