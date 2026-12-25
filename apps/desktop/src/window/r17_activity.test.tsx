import { cleanup, fireEvent, render, screen } from "@solidjs/testing-library";
import { afterAll, afterEach, beforeAll, beforeEach, expect, it, vi } from "vitest";
import { createSignal, flush } from "solid-js";
import { useDisplayNow } from "../state/clock";
import type { EmulatorFactory } from "../terminal/emulator";
import type { Kind } from "@contracts/Kind";
import type { RailNode } from "@contracts/agent/RailNode";
import { RequestedApp as App } from "../testing/requestedApp";
import type { FakeApp } from "../testing/fakeApp";
import { fakeEmulators } from "../terminal/paneHarness";
import { openProjectPage } from "../testing/menuProbe";
import { createFakeApp } from "../testing/fakeApp";
import { agent, door, event, NOW } from "../testing/nodes";

vi.hoisted(() => vi.useFakeTimers({ toFake: ["Date", "performance", "setTimeout", "clearTimeout", "setInterval", "clearInterval", "requestAnimationFrame", "cancelAnimationFrame"] }));

const intervals = new Set<Parameters<typeof clearInterval>[0]>();

const stopped: (Kind | null)[] = ["idle", "blocked", "needs-you", "error", "done", null];

const visibility = (value: "hidden" | "visible") => {
  Object.defineProperty(document, "visibilityState", { value, configurable: true });
  document.dispatchEvent(new Event("visibilitychange"));
  flush();
};

let revision = 1;

const status = (app: FakeApp, id: string, kind: Kind) => {
  app.emit(event({ name: "agent.status", data: { id, attempt: "1", status_revision: String(++revision), status: { kind, label: "stopped", since: Date.now(), finished: "0" } } }));
  flush();
};

const settle = () => vi.advanceTimersByTimeAsync(0);

const mount = async (nodes: RailNode[] = [door("a", "working", "building", { worktree: { path: "/p/a", branch: "a", adopted: false, base: "main" } })], setup?: (app: FakeApp) => void, createEmulator?: EmulatorFactory) => {
  localStorage.setItem("roundup:viewer", JSON.stringify({ frame: { open: false } }));
  const app = createFakeApp();
  app.opened.project = { path: "/p", name: "p" };
  app.handlers["rail.tree"] = () => nodes;
  app.handlers["project.resources"] = ({ id }) => ({ id, memory_bytes: -1, cpu_percent: -1, disk_bytes: null });
  app.handlers["agent.changedFiles"] = () => ({ files: [{ path: "a.ts", status: "modified", line: 1, counts: null, blob: null }] });

  setup?.(app);
  const clock = vi.fn(() => Date.now());
  const view = render(() => <App app={app} clock={clock} reducedMotion={() => true} prepareIdle={open => open.showView("resources")} createEmulator={createEmulator ?? fakeEmulators().factory} />);
  await settle();

  for (let i = 0; i < 400 && !document.querySelector(".resource-strip"); i++) { await new Promise(resolve => setImmediate(resolve)); await settle(); }

  expect(document.querySelector(".resource-strip")).not.toBeNull();
  const row = document.querySelector(`.rail-row[data-id="${nodes[0]?.id}"]`);

  if (row) fireEvent.click(row);
  await settle();

  return { app, clock, view };
};

// The links header's chunk loads on first use; a load that lands late reads links after the call log is cleared.
beforeAll(() => import("../links/catalogue"));

beforeEach(() => {
  vi.setSystemTime(NOW); visibility("visible");
  intervals.clear();
  const start = globalThis.setInterval;
  const stop = globalThis.clearInterval;
  vi.spyOn(globalThis, "setInterval").mockImplementation((...args) => {
    const id = start(...args);
    intervals.add(id);

    return id;
  });
  vi.spyOn(globalThis, "clearInterval").mockImplementation((id) => { intervals.delete(id); stop(id); });
});

afterEach(() => { cleanup(); localStorage.clear(); vi.restoreAllMocks(); vi.clearAllTimers(); visibility("visible"); });

afterAll(() => vi.useRealTimers());

it("r17_hidden_or_stopped_app_has_no_periodic_work", async () => {
  for (const kind of stopped) {
    const { app, clock, view } = await mount([agent("a", "idle", "stopped", { status: kind === null ? null : { kind, label: "stopped", since: NOW, finished: "0" } })]);
    const reads = clock.mock.calls.length;
    app.calls.length = 0;
    await vi.advanceTimersByTimeAsync(60_000);
    expect(clock).toHaveBeenCalledTimes(reads);
    expect(app.calls).toEqual([]);
    view.unmount();
  }

  const empty = await mount([]);
  expect(intervals.size).toBe(0);
  empty.view.unmount();
  visibility("hidden");
  const { app, clock } = await mount();
  const reads = clock.mock.calls.length;
  app.calls.length = 0;
  await vi.advanceTimersByTimeAsync(60_000);
  expect(clock).toHaveBeenCalledTimes(reads);
  expect(app.calls).toEqual([]);
});

it("r17_any_working_descendant_or_connected_project_keeps_the_clock_live", async () => {
  const { app, clock } = await mount([door("a", "done", "stopped"), agent("child", "idle", "stopped", { parent: "a" })], (app) => {
    app.add("/other");
    app.of("/p");
    app.of("/other").handlers["rail.tree"] = () => [agent("other", "idle", "stopped")];
  });

  expect(intervals.size).toBe(0);
  status(app, "child", "working");
  await settle();
  expect(intervals.size).toBe(1);
  let reads = clock.mock.calls.length;
  await vi.advanceTimersByTimeAsync(15_000);
  expect(clock).toHaveBeenCalledTimes(reads + 1);
  status(app, "child", "done");
  expect(intervals.size).toBe(0);
  reads = clock.mock.calls.length;
  app.calls.length = 0;
  await vi.advanceTimersByTimeAsync(60_000);
  expect(clock).toHaveBeenCalledTimes(reads);
  expect(app.calls).toEqual([]);
  status(app.of("/other"), "other", "working");
  await settle();
  expect(intervals.size).toBe(1);
  app.exitDaemon({ code: 0 }, "/other");
  expect(intervals.size).toBe(0);
  reads = clock.mock.calls.length;
  await vi.advanceTimersByTimeAsync(60_000);
  expect(clock).toHaveBeenCalledTimes(reads);
});

it("r17_resume_reads_current_time_without_catch_up", async () => {
  visibility("hidden");
  const { app, clock, view } = await mount();
  const reads = clock.mock.calls.length;
  await vi.advanceTimersByTimeAsync(3_600_000);
  visibility("visible");
  expect(clock).toHaveBeenCalledTimes(reads + 1);
  expect(clock.mock.results.at(-1)?.value).toBe(NOW + 3_600_000);
  visibility("visible");
  status(app, "a", "working");
  expect(intervals.size).toBe(1);
  expect(clock).toHaveBeenCalledTimes(reads + 1);
  await vi.advanceTimersByTimeAsync(15_000);
  expect(clock).toHaveBeenCalledTimes(reads + 2);
  view.unmount();
  expect(intervals.size).toBe(0);
  visibility("hidden");
  visibility("visible");
  expect(clock).toHaveBeenCalledTimes(reads + 2);
});

it("r17_blur_is_not_hide", async () => {
  const { clock } = await mount();
  const reads = clock.mock.calls.length;
  window.dispatchEvent(new Event("blur"));
  await vi.advanceTimersByTimeAsync(15_000);
  expect(clock).toHaveBeenCalledTimes(reads + 1);
  expect(intervals.size).toBe(1);
});

it("r17_events_and_explicit_refresh_work_while_suspended", async () => {
  const { app } = await mount([door("a", "idle", "stopped", { worktree: { path: "/p/a", branch: "branch-a", adopted: false, base: "main" } })]);
  status(app, "a", "blocked");
  await settle();
  expect(screen.getAllByRole("img", { name: /^Blocked/ }).length).toBeGreaterThan(0);
  expect(intervals.size).toBe(0);
  app.calls.length = 0;
  await vi.advanceTimersByTimeAsync(60_000);
  expect(app.calls).toEqual([]);
});

it.each(["hidden", "stopped", "transition"] as const)("r19_hidden_or_stopped_app_has_zero_live_intervals: %s", async (initial) => {
  const assertSleeping = async (app: FakeApp) => {
    expect(intervals.size).toBe(0);
    app.calls.length = 0;
    await vi.advanceTimersByTimeAsync(60_000);
    expect(app.calls).toEqual([]);
  };

  visibility(initial === "hidden" ? "hidden" : "visible");
  let active = initial !== "stopped";

  const { app } = await mount([door("a", active ? "working" : "done", "building")]);

  if (initial === "transition") {
    expect(intervals.size).toBeGreaterThan(0);
    visibility("hidden");
    await settle();
  }

  await assertSleeping(app);

  if (initial === "transition") {
    openProjectPage("view:resources", "/p");
    await settle();
    visibility("visible");
    await settle();
    expect(intervals.size).toBeGreaterThan(0);
    active = false;
    status(app, "a", "done");
    await settle();
    await assertSleeping(app);
  }
});

it("u3308_idle_display_clock_demand_never_enables_periodic_rpcs", async () => {
  const [active, activate] = createSignal(false);
  const emulators = fakeEmulators();
  let board: (() => number) | undefined;

  const { app, clock, view } = await mount([
    door("a", "idle", "stopped", { worktree: { path: "/p/a", branch: "branch-a", adopted: false, base: "main" } }),
  ], undefined, (id) => {
    board = useDisplayNow(active);

    return emulators.factory(id);
  });

  expect(board).toBeDefined();
  expect(app.calls.some((call) => call.method === "agent.worktreeState")).toBe(true);
  activate(true);
  await settle();
  expect(board!()).toBe(NOW);
  expect(intervals.size).toBe(1);
  app.calls.length = 0;
  await vi.advanceTimersByTimeAsync(60_000);
  expect(board!()).toBe(NOW + 60_000);
  expect(app.calls).toEqual([]);
  visibility("hidden");
  expect(intervals.size).toBe(0);
  const reads = clock.mock.calls.length;
  await vi.advanceTimersByTimeAsync(3_600_000);
  visibility("visible");
  await settle();
  expect(clock).toHaveBeenCalledTimes(reads + 1);
  expect(board!()).toBe(NOW + 3_660_000);
  expect(app.calls).toEqual([]);
  activate(false);
  flush();
  expect(intervals.size).toBe(0);
  activate(true);
  flush();
  expect(intervals.size).toBe(1);
  view.unmount();
  expect(intervals.size).toBe(0);
  const disposed = clock.mock.calls.length;
  visibility("hidden");
  visibility("visible");
  await vi.advanceTimersByTimeAsync(60_000);
  expect(clock).toHaveBeenCalledTimes(disposed);
});
