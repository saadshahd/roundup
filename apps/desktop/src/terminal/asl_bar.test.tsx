import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, assert, expect, it } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import { RpcError } from "../app/seam";
import { agent, door, event, info } from "../testing/nodes";
import { copy } from "./copy";
import { callsTo, mountRailAndPane } from "./paneHarness";

afterEach(cleanup);

const KEPT = "t-kept";

const asleep = { terminal_id: null, can_resume: true, has_conversation: true, ended_by: "asleep" } as const;

const sleeper = (over: { kept_terminal?: string } = { kept_terminal: KEPT }) =>
  agent("a", "idle", "asleep", { name: "job", overview: { program: "Claude Code", id: "11111111-2222-4333-8444-555555555555" }, ...asleep, ...over });

const mount = async (shown: RailNode) => {
  const mounted = await mountRailAndPane([shown]);
  const { app, connected } = mounted;

  connected.rail.select(shown.id);
  flush();

  const tree = async (node: RailNode) => {
    app.handlers["rail.tree"] = () => [structuredClone(node)];
    app.emit(event({ name: "rail.changed" }));
    await connected.rail.refresh();
    flush();
  };

  return { ...mounted, tree };
};

const bar = () => screen.getByRole("group", { name: "Asleep — conversation kept" });

const bars = (container: HTMLElement) => [...container.querySelectorAll(".stopped-bar")];

const age = () => document.querySelector(".rail-row .row-age")?.textContent;

it("asl11_selecting_or_typing_never_wakes", async () => {
  const { app, connected, emulators } = await mount(sleeper());

  await waitFor(() => { expect(callsTo(app, "terminal.snapshot")).toEqual([{ id: KEPT }]); });

  const kept = emulators.get(KEPT);

  assert(kept?.host);

  fireEvent.click(screen.getByRole("treeitem", { name: "job, Asleep" }));
  kept.focus();
  kept.type(new TextEncoder().encode("hello\r"));
  fireEvent.paste(kept.host.children[0] ?? kept.host, { clipboardData: { getData: () => "pasted", items: [], files: [], types: ["text/plain"] } });
  kept.scroll(false);
  await connected.rail.refresh({ terminals: true });

  expect(kept.pasted).toEqual([]);

  for (const method of ["agent.resume", "rail.startDoor", "terminal.write", "terminal.resize"]) expect(callsTo(app, method), method).toEqual([]);
});

it.each([
  ["Agent", sleeper()],
  ["Door", door("a", "idle", "asleep", { name: "job", ...asleep, kept_terminal: KEPT })],
])("asl16_an_asleep_pane_is_read_only_with_one_bar %s", async (_role, node) => {
  const { app, container, emulators, tree } = await mount(node);

  app.handlers["terminal.list"] = () => [info(KEPT, { running: false, owner: "a" })];
  await waitFor(() => { expect(callsTo(app, "terminal.snapshot")).toEqual([{ id: KEPT }]); });
  expect(app.outputSubscriptions).toEqual([]);

  const kept = emulators.get(KEPT);

  assert(kept?.host);

  kept.select("last words");
  kept.focus();
  fireEvent.copy(kept.host.children[0] ?? kept.host);
  await waitFor(() => { expect(app.clipboardWrites).toEqual(["last words"]); });

  expect(bars(container)).toEqual([bar()]);
  expect(container.querySelector(".pane-door")).toBeNull();

  const wake = within(bar()).getByRole("button", { name: "Wake" });

  wake.focus();
  expect(document.activeElement).toBe(wake);
  expect(wake.tabIndex).toBe(0);

  const { kept_terminal: _gone, ...restarted } = node;

  await tree(restarted);
  screen.getByText("No output kept from an earlier run.");
  expect(container.querySelector(".pane-door")).toBeNull();
  expect(bars(container)).toEqual([bar()]);
  within(bar()).getByRole("button", { name: "Wake" });
});

it.each([
  ["refused", -32003],
  ["failed inside the Daemon", -32603],
])("asl17_waking_shows_in_place_and_returns_on_failure %s", async (_failure, code) => {
  const { app, connected, container, emulators, tree } = await mount(sleeper());
  const resumes: PromiseWithResolvers<RailNode>[] = [];

  app.handlers["agent.resume"] = () => {
    const next = Promise.withResolvers<RailNode>();

    resumes.push(next);

    return next.promise;
  };

  const waking = agent("a", "working", "starting", { name: "job", terminal_id: null });
  const group = bar();
  const wake = within(group).getByRole("button");

  const isWaking = () => {
    expect(age()).toBe(copy.waking);
    expect(bar()).toBe(group);
    expect(wake.getAttribute("aria-busy")).toBe("true");
    expect(within(group).getByRole("button")).toBe(wake);
    within(wake).getByText(copy.waking);
    expect(container.querySelector(`[data-terminal="${KEPT}"]`)).not.toBeNull();
    expect(container.querySelector(".pane .empty-state")).toBeNull();
  };

  const isAsleep = () => {
    expect(age()).toMatch(/^Asleep · /);
    expect(bar()).toBe(group);
    expect(wake.getAttribute("aria-busy")).toBeNull();
  };

  isAsleep();
  fireEvent.click(wake);
  flush();
  isWaking();
  await tree(waking);
  isWaking();
  fireEvent.click(wake);
  expect(callsTo(app, "agent.resume")).toEqual([{ id: "a", mode: "normal" }]);

  await tree(sleeper());
  resumes[0]?.reject(new RpcError(code, "claude did not start"));
  await waitFor(isAsleep);
  await screen.findByText(/claude did not start/);

  await tree(waking);
  isWaking();
  fireEvent.click(wake);
  expect(callsTo(app, "agent.resume")).toHaveLength(1);

  await tree(agent("a", "idle", "ready", { name: "job", terminal_id: "t-new" }));
  await waitFor(() => { expect(bars(container)).toEqual([]); });
  expect(emulators.get("t-new")?.host).not.toBeNull();
  expect(container.querySelector('[data-terminal="t-new"]')).not.toBeNull();
  expect(connected.rail.launching("a")).toBe(false);
});
