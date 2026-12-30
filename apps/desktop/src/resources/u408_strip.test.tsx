import { cleanup, render } from "@solidjs/testing-library";
import { createSignal, flush } from "solid-js";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import type { AgentResources as Resources } from "@contracts/project/AgentResources";
import { RpcError } from "../app/seam";
import { connectProject, ConnectedProjectContext } from "../state/connectedProject";
import { createFakeApp } from "../testing/fakeApp";
import { agent, door, event, NOW, terminal, workstream } from "../testing/nodes";
import { cpuText, sizeText } from "./format";
import { ResourceStrip } from "./ResourceStrip";
import { mountRail } from "../rail/railFixture";

const RESULT: Resources = { id: "a", memory_bytes: 412e6, cpu_percent: 18, disk_bytes: 2.1e9 };

const mount = async (tree: RailNode[], options: { select?: string | null; result?: () => Resources | Promise<Resources> } = {}) => {
  const app = createFakeApp();
  const [exit, setExit] = createSignal<{ code: number | null } | null>(null);

  app.handlers["rail.tree"] = () => tree;
  app.handlers["project.resources"] = options.result ?? (() => RESULT);

  const connected = await connectProject(app, { name: "p", path: "/p" }, () => false, () => NOW, exit);

  connected.showView("resources");
  connected.rail.select(options.select === undefined ? "a" : options.select);

  const view = render(() => (
    <ConnectedProjectContext value={connected}>
      <ResourceStrip />
    </ConnectedProjectContext>
  ));

  const calls = () => app.calls.filter((call) => call.method === "project.resources").length;

  return { app, connected, view, calls, setExit };
};

const strip = () => document.querySelector<HTMLElement>(".resource-inspection");

const NAMES = new Map([["Resident memory", "memory"], ["CPU of one core", "cpu"], ["Worktree on disk", "disk"]]);

const valueWords = (item: Element): string => {
  const name = NAMES.get(item.querySelector(".resource-name")?.textContent ?? "");

  return `${name} ${item.querySelector(".resource-num")?.textContent}`;
};

const words = () => {
  const values = [...document.querySelectorAll(".resource-inspection .resource-value")].map(valueWords).join(" · ");
  const notice = document.querySelector(".resource-stale")?.getAttribute("aria-label") ?? "";

  return [values, notice].filter(Boolean).join(" | ");
};

let revision = 1;

const push = (app: ReturnType<typeof createFakeApp>, id = "a") =>
  app.emit(event({ name: "agent.status", data: { id, attempt: "1", status_revision: String(++revision), status: { kind: "working", label: "building", since: NOW, finished: "0" } } }));

const settle = async (ms = 0) => {
  await vi.advanceTimersByTimeAsync(ms);
};

beforeEach(() => vi.useFakeTimers());

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe("u408 the Resource strip", () => {
  it("re9131_the_strip_asks_for_its_own_agent", async () => {
    const { app } = await mount([agent("a", "working", "x"), agent("b", "working", "y")]);
    await settle();

    expect(app.calls.filter((call) => call.method === "project.resources").map((call) => call.params)).toEqual([{ id: "a" }]);
  });

  it("u408_units_round_by_magnitude_and_never_nan", () => {
    const cases: [number, string][] = [[0, "0 B"], [999, "999 B"], [1000, "1.0 KB"], [812000, "812 KB"], [4.25e6, "4.3 MB"], [2.1e9, "2.1 GB"], [999.9e9, "1.0 TB"], [12.3e12, "12.3 TB"], [412e6, "412 MB"]];

    for (const [bytes, text] of cases) expect(sizeText(bytes)).toBe(text);

    for (const bad of [-1, Number.NaN, Number.POSITIVE_INFINITY, null, undefined]) expect(sizeText(bad)).toBe("–");

    expect(cpuText(18.5)).toBe("19%");
    expect(cpuText(-3)).toBe("–");
    expect(cpuText(Number.NaN)).toBe("–");
  });

  it("u408_other_selections_are_empty_and_make_no_calls", async () => {
    const { connected, calls, app } = await mount([agent("a", "done", "x"), workstream("w"), terminal("t"), agent("b", "working", "y")], { select: "a" });

    for (const selection of ["a", "w", "t", null]) {
      connected.showView("resources");
  connected.rail.select(selection);
      await settle(6000);
      expect(words()).toBe("");
      expect(calls()).toBe(0);
    }

    connected.showView("resources");
  connected.rail.select("b");
    await settle();
    expect(calls()).toBe(1);
    app.handlers["project.resources"] = () => { throw new RpcError(-32603, "gone"); };

    push(app, "b");
    await settle(2000);
    expect(calls()).toBe(6);
    connected.showView("resources");
  connected.rail.select("w");
    await settle(6000);
    expect(words()).toBe("");
    expect(calls()).toBe(6);
    connected.showView("resources");
  connected.rail.select("b");
    await settle();
    expect(calls()).toBe(11);
  });

  it("u408_a_running_door_shows_its_own_values", async () => {
    await mount([door("a", "working", "x")]);
    await settle();
    expect(document.querySelectorAll(".resource-value")).toHaveLength(3);
  });

  it("u4277c_resources_distinguishes_loading_empty_failure_and_close", async () => {
    let release!: (value: Resources) => void;
    const { app, connected } = await mount([agent("a", "working", "x")], { result: () => new Promise(resolve => { release = resolve; }) });
    await settle();
    expect(strip()?.getAttribute("aria-busy")).toBe("true");
    release({ ...RESULT, memory_bytes: -1, cpu_percent: -1, disk_bytes: null });
    await settle();
    expect(strip()?.getAttribute("aria-busy")).toBe("false");
    expect(strip()?.querySelector('.resource-values [role="status"][data-state="on"]')).not.toBeNull();
    expect(document.querySelectorAll(".resource-value")).toHaveLength(0);
    app.handlers["project.resources"] = () => { throw new RpcError(-32603, "gone"); };

    push(app);
    await settle(2000);
    expect(strip()?.querySelector('.resource-values [role="status"][data-state="on"]')).toBeNull();
    strip()?.querySelector<HTMLButtonElement>('button')?.click();
    flush();
    expect(connected.hasView("resources")).toBe(false);
    expect(app.calls.filter(call => ["agent.spawn", "ask.send", "terminal.write"].includes(call.method))).toHaveLength(0);
  });

  it("re9023_resource_strip_reads_on_the_resources_event", async () => {
    const moved = (id: string) => event({ name: "agent.resourcesChanged", data: { id, load: null } });
    let sample = RESULT;

    const { app, calls, view } = await mount([agent("a", "working", "x"), agent("b", "working", "y")], { result: () => sample });

    await settle();
    expect(calls()).toBe(1);
    sample = { ...RESULT, memory_bytes: 900e6 };
    app.emit(moved("b"));
    await settle();
    expect(calls()).toBe(1);
    app.emit(moved("a"));
    await settle();
    expect(calls()).toBe(2);
    expect(words()).toContain(`memory ${sizeText(900e6)}`);
    view.unmount();
  });

  it("re8934d_resource_strip_reads_on_a_push_not_a_poll", async () => {
    let release: (value: Resources) => void = () => {};

    const { app, calls } = await mount([agent("a", "working", "x")], { result: () => new Promise<Resources>((resolve) => (release = resolve)) });
    await settle();
    expect(calls()).toBe(1);

    await settle(60_000);
    expect(calls()).toBe(1);

    push(app);
    push(app);
    push(app, "b");
    await settle();
    expect(calls()).toBe(1);

    release(RESULT);
    await settle();
    expect(calls()).toBe(2);
  });

  it("re8934d_no_timer_registers_over_60_s_idle", async () => {
    const { calls } = await mount([agent("a", "working", "x")]);
    await settle();

    const interval = vi.spyOn(globalThis, "setInterval");
    const timeout = vi.spyOn(globalThis, "setTimeout");

    await settle(60_000);
    expect(interval).not.toHaveBeenCalled();
    expect(timeout).not.toHaveBeenCalled();
    expect(calls()).toBe(1);
  });

  it("u408_stops_on_hide_tab_close_and_daemon_exit", async () => {
    const { calls, setExit, view } = await mount([agent("a", "working", "x")]);
    await settle();
    expect(calls()).toBe(1);

    Object.defineProperty(document, "visibilityState", { value: "hidden", configurable: true });
    document.dispatchEvent(new Event("visibilitychange"));
    await settle(10_000);
    expect(calls()).toBe(1);

    Object.defineProperty(document, "visibilityState", { value: "visible", configurable: true });
    document.dispatchEvent(new Event("visibilitychange"));
    await settle();
    expect(calls()).toBe(2);

    setExit({ code: 1 });
    await settle(10_000);
    expect(calls()).toBe(2);

    view.unmount();
  });

  it("u408_a_late_response_for_another_selection_is_dropped", async () => {
    let release: (value: Resources) => void = () => {};

    const { connected } = await mount([agent("a", "working", "x"), agent("b", "working", "y")], { result: () => new Promise<Resources>((resolve) => (release = resolve)) });

    await settle();
    connected.showView("resources");
  connected.rail.select("b");
    release(RESULT);
    await settle();

    expect(words()).toBe("");
  });

  it("u408_a_failed_call_keeps_the_last_values_and_says_so", async () => {
    const { app } = await mount([agent("a", "working", "x")]);
    await settle();
    expect(document.querySelector('.resource-stale[data-state="on"]')).toBeNull();

    app.handlers["project.resources"] = () => {
      throw new RpcError(-32603, "gone");
    };

    push(app);
    await settle(2000);
    expect(document.querySelector(".resource-stale[role=status]")?.getAttribute("aria-label")?.length).toBeGreaterThan(0);
    expect(strip()!.querySelector('.resource-stale[role="status"]')?.getAttribute("aria-live")).toBe("off");
    expect(document.querySelectorAll(".resource-value")).toHaveLength(3);

    app.handlers["project.resources"] = () => RESULT;
    push(app);
    await settle(2000);
    expect(document.querySelector('.resource-stale[data-state="on"]')).toBeNull();
  });
});

describe("u444 the Resource strip is the quiet last line", () => {
  it("u444_each_value_is_an_icon_and_a_number_with_a_name", async () => {
    await mount([agent("a", "working", "x")]);
    await settle();

    const values = [...document.querySelectorAll(".resource-value")];

    expect(values.length).toBe(3);

    for (const value of values) {
      expect(value.querySelector("svg.icon")?.getAttribute("aria-hidden")).toBe("true");
      expect(value.hasAttribute("title")).toBe(false);
    }

    expect([...document.querySelectorAll(".resource-num")].map((number) => number.textContent).join(" ")).not.toMatch(/[a-z]{3}/i);
  });

  it("u444_a_missing_value_hides_with_its_icon", async () => {
    await mount([agent("a", "working", "x")], { result: () => ({ id: "a", memory_bytes: 1, cpu_percent: -1, disk_bytes: null }) });
    await settle();

    expect(document.querySelectorAll(".resource-value").length).toBe(1);
  });
});

it("r18_non_working_selection_retains_its_sample_without_polling", async () => {
  const { connected, app, calls } = await mount([agent("a", "working", "building"), agent("b", "working", "building")]);
  await settle();
  expect(calls()).toBe(1);

  for (const kind of ["idle", "blocked", "needs-you", "error", "done"] as const) {
    app.emit(event({ name: "agent.status", data: { id: "a", attempt: "1", status_revision: String(++revision), status: { kind, label: "stopped", since: NOW, finished: "0" } } }));
    await settle(6000);
    expect(calls()).toBe(1);
    expect(document.querySelectorAll(".resource-value")).toHaveLength(3);
  }

  app.handlers["rail.tree"] = () => [agent("a", "idle", "stopped", { status: null }), agent("b", "working", "building")];
  app.emit(event({ name: "rail.changed" }));
  await settle(6000);
  expect(calls()).toBe(1);
  expect(document.querySelectorAll(".resource-value")).toHaveLength(3);
  connected.showView("resources");
  connected.rail.select("b");
  await settle();
  connected.showView("resources");
  connected.rail.select("a");
  await settle(6000);
  expect(words()).toBe("");
  expect(calls()).toBe(2);
});

it("r18_working_selection_resumes_one_visible_read", async () => {
  const { app, calls, view, setExit } = await mount([agent("a", "idle", "stopped")]);
  await settle(6000);
  expect(calls()).toBe(0);
  app.emit(event({ name: "agent.status", data: { id: "a", attempt: "1", status_revision: "2", status: { kind: "working", label: "building", since: NOW, finished: "0" } } }));
  await settle();
  expect(calls()).toBe(1);
  Object.defineProperty(document, "visibilityState", { value: "hidden", configurable: true });
  document.dispatchEvent(new Event("visibilitychange"));
  await settle(60_000);
  expect(calls()).toBe(1);
  expect(document.querySelectorAll(".resource-value")).toHaveLength(3);
  Object.defineProperty(document, "visibilityState", { value: "visible", configurable: true });
  document.dispatchEvent(new Event("visibilitychange"));
  document.dispatchEvent(new Event("visibilitychange"));
  await settle();
  expect(calls()).toBe(2);
  setExit({ code: 0 });
  await settle();
  push(app);
  await settle(6000);
  expect(calls()).toBe(2);
  view.unmount();
});

it("z3788c_resource_visibility_releases_the_retired_owner", async () => {
  const visibility = vi.fn(() => "visible");
  const original = Object.getOwnPropertyDescriptor(document, "visibilityState");

  Object.defineProperty(document, "visibilityState", { configurable: true, get: visibility });

  try {
    const retired = await mount([agent("a", "working", "building")]);
    await settle();
    retired.view.unmount();
    const current = await mount([agent("a", "working", "building")]);
    await settle();
    visibility.mockClear();
    visibility.mockReturnValue("hidden");

    document.dispatchEvent(new Event("visibilitychange"));
    await settle(6000);

    expect(visibility).toHaveBeenCalledTimes(1);
    expect(retired.calls()).toBe(1);
    expect(current.calls()).toBe(1);

    visibility.mockReturnValue("visible");
    document.dispatchEvent(new Event("visibilitychange"));
    await settle();

    expect(current.calls()).toBe(2);
    expect(retired.calls()).toBe(1);
    current.view.unmount();
    visibility.mockClear();
    document.dispatchEvent(new Event("visibilitychange"));
    expect(visibility).not.toHaveBeenCalled();
  } finally {
    if (original) Object.defineProperty(document, "visibilityState", original);
    else Reflect.deleteProperty(document, "visibilityState");
  }
});

it("u408_the_rail_holds_none_of_it", async () => {
  const { app, connected } = await mountRail([agent("a", "working", "x")]);
  app.handlers["project.resources"] = () => RESULT;
  connected.showView("resources");
  connected.rail.select("a");
  await settle();

  expect(document.querySelector(".resource-value, .resource-num, .resource-stale")).toBeNull();
});
