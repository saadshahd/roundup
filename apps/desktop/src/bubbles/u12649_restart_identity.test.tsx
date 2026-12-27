import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it } from "vitest";
import { flush } from "solid-js";
import { event, info, workstream } from "../testing/nodes";
import { bubbleCalls, mountBubbles, TREE } from "./bubblesFixture";
import { placesStorage } from "./places";

const A = info("1", { owner: "a", title: "cargo test", incarnation: "A" });

const B = info("2", { owner: "w", title: "zsh", incarnation: "B" });

const C = info("3", { owner: "b", title: "other run", incarnation: "C" });

const AFTER = [{ ...B, id: "1" }, { ...C, id: "2" }];

const shown = () => Object.fromEntries([...document.querySelectorAll<HTMLElement>(".bubble")].map(bubble => [bubble.dataset.bubble, bubble.querySelector(".bubble-name")?.textContent]));

const restart = async (mounted: Awaited<ReturnType<typeof mountBubbles>>, listed = AFTER) => {
  mounted.setListed(listed);
  mounted.app.emit(event({ name: "terminal.changed" }));
  await mounted.connected.rail.settled();
  await waitFor(() => expect(mounted.connected.rail.terminals().map(terminal => terminal.incarnation)).toEqual(listed.map(terminal => terminal.incarnation)));
  flush();
};

const writes = (mounted: Awaited<ReturnType<typeof mountBubbles>>) => mounted.app.calls.filter(call => call.method === "terminal.write");

beforeEach(() => { window.localStorage.clear(); window.sessionStorage.clear(); });

afterEach(cleanup);

it("u12649a_an_open_bubble_follows_its_incarnation_across_a_restart", async () => {
  const mounted = await mountBubbles("w", [A, B, C]);

  await waitFor(() => expect(shown()).toEqual({ 2: "zsh" }));
  const before = mounted.emulators.made.get("2");

  await restart(mounted);
  await waitFor(() => expect(shown()).toEqual({ 1: "zsh" }));
  await waitFor(() => expect(mounted.app.outputSubscriptions.filter(subscription => subscription.id === "1" && !subscription.released)).toHaveLength(1));
  expect(mounted.emulators.made.get("1")).toBeDefined();
  expect(mounted.emulators.made.get("1")).not.toBe(before);
});

it("u12649a_a_bubble_whose_shell_ended_closes_instead_of_showing_another", async () => {
  const mounted = await mountBubbles("a", [A, B, C]);

  await waitFor(() => expect(shown()).toEqual({ 1: "cargo test", 2: "zsh" }));
  const ended = mounted.emulators.made.get("1");

  await restart(mounted);
  await waitFor(() => expect(shown()).toEqual({ 1: "zsh" }));
  expect(ended?.disposed).toBe(true);
  expect(mounted.emulators.made.get("1")).not.toBe(ended);
});

it("u12649b_input_after_a_restart_never_names_another_terminal", async () => {
  const mounted = await mountBubbles("a", [A, B, C]);

  await waitFor(() => expect(shown()).toEqual({ 1: "cargo test", 2: "zsh" }));
  const ended = mounted.emulators.made.get("1");

  await restart(mounted);
  await waitFor(() => expect(shown()).toEqual({ 1: "zsh" }));
  ended?.focus();
  flush();
  ended?.type(new TextEncoder().encode("x"));
  await new Promise(resolve => setTimeout(resolve, 50));
  expect(writes(mounted)).toEqual([]);
  mounted.emulators.made.get("1")?.focus();
  flush();
  mounted.emulators.made.get("1")?.type(new TextEncoder().encode("y"));
  await waitFor(() => expect(writes(mounted).map(call => call.params)).toEqual([expect.objectContaining({ id: "1" })]));
});

const pull = (to: number) => {
  const fire = (type: string, target: Element | Window, x: number, buttons: number) => {
    const move = new MouseEvent(type, { clientX: x, clientY: 300, bubbles: true, cancelable: true, button: buttons === 0 || type === "pointerdown" ? 2 : -1, buttons });

    Object.defineProperty(move, "pointerType", { value: "mouse" });
    target.dispatchEvent(move);
    flush();
  };

  fire("pointerdown", document.body, 400, 2);
  fire("pointermove", window, to, 2);
  fire("pointerup", window, to, 0);
};

const left = (id: string) => parseFloat(document.querySelector<HTMLElement>(`.bubble[data-bubble="${id}"]`)?.style.left ?? "NaN");

const tab = (id: string) => document.querySelector<HTMLElement>(`.terminal-tab[data-bubble="${id}"]`);

const needTab = (id: string): HTMLElement => {
  const found = tab(id);

  if (found === null) throw new Error(`no tab ${id}`);

  return found;
};

const D = info("3", { owner: "a", title: "other run", incarnation: "D" });

const KEPT = [{ ...B, id: "1" }, { ...D, id: "2" }];

it("u12649c_no_kept_terminal_id_names_another_terminal_after_a_restart", async () => {
  placesStorage("/p").write({
    "1": { x: 16, y: 16, w: 600, h: 300, min: false },
    "2": { x: 32, y: 32, w: 610, h: 300, min: true },
    "3": { x: 48, y: 48, w: 620, h: 300, min: false },
  });
  const door = (id: string) => [...TREE.slice(0, 3), workstream("other", { order: 1, terminal_id: id })];
  const mounted = await mountBubbles("a", [A, B, D], door("7"));
  const field = () => document.querySelector<HTMLInputElement>(".terminal-tab-editor input");

  const input = (): HTMLInputElement => {
    const found = field();

    if (found === null) throw new Error("no editor");

    return found;
  };

  await waitFor(() => expect(shown()).toEqual({ 1: "cargo test", 2: "zsh", 3: "other run" }));
  await waitFor(() => expect(mounted.app.calls.some(call => call.method === "terminal.snapshot")).toBe(true));
  expect(mounted.connected.rail.nodes.find(node => node.id === "other")).toMatchObject({ terminal_id: "7" });
  fireEvent.dblClick(needTab("3"));
  flush();
  await waitFor(() => expect(field()).not.toBeNull());
  fireEvent.input(input(), { target: { value: "kept words" } });
  flush();
  fireEvent.keyDown(input(), { key: "Escape" });
  flush();
  await waitFor(() => expect(field()).toBeNull());
  const draft = { destination: { surface: "bubbles", object: "D", recipient: "3" }, value: { name: "kept words", base: "other run" } };

  expect(mounted.connected.drafts.list()).toEqual([expect.objectContaining(draft)]);
  tab("2")?.focus();
  flush();
  await waitFor(() => expect(mounted.app.outputSubscriptions.some(subscription => subscription.id === "2" && !subscription.released)).toBe(true));
  mounted.app.emitOutput("2", "building");
  await waitFor(() => expect(tab("2")?.querySelector("[data-state]") ?? null).not.toBeNull());
  tab("3")?.focus();
  flush();
  await waitFor(() => expect(document.activeElement?.closest("[data-bubble]")?.getAttribute("data-bubble")).toBe("3"));
  const trees = bubbleCalls(mounted.app, "rail.tree").length;

  mounted.app.handlers["rail.tree"] = () => door("8");
  await restart(mounted, KEPT);
  await waitFor(() => expect(shown()).toEqual({ 1: "zsh", 2: "other run" }));

  expect([...document.querySelectorAll(".terminal-tab")].map(node => node.getAttribute("aria-label"))).toEqual(["zsh", "other run"]);
  expect(placesStorage("/p").read()).toEqual({
    "1": { x: 32, y: 32, w: 610, h: 300, min: true },
    "2": { x: 48, y: 48, w: 620, h: 300, min: false },
  });
  await waitFor(() => expect(tab("1")?.querySelector("[data-state]") ?? null).not.toBeNull());
  expect(tab("2")?.querySelector("[data-state]") ?? null).toBeNull();
  await waitFor(() => expect(bubbleCalls(mounted.app, "rail.tree").length).toBeGreaterThan(trees));
  await waitFor(() => expect(mounted.connected.rail.nodes.find(node => node.id === "other")).toMatchObject({ terminal_id: "8" }));
  expect(mounted.connected.rail.selected()).toBe("a");
  expect(mounted.connected.rail.terminalExit("1")).toBeNull();
  expect(mounted.connected.rail.terminalExit("2")).toBeNull();
  expect(mounted.connected.drafts.list()).toEqual([expect.objectContaining(draft)]);
  expect(mounted.connected.drafts.list().some(after => after.destination.recipient === "2")).toBe(false);
  fireEvent.dblClick(needTab("2"));
  flush();
  await waitFor(() => expect(field()).not.toBeNull());
  expect(input().value).toBe("other run");
  fireEvent.keyDown(input(), { key: "Escape" });
  flush();
  await waitFor(() => expect(field()).toBeNull());
  tab("2")?.focus();
  flush();
  await waitFor(() => expect(document.activeElement?.closest("[data-bubble]")?.getAttribute("data-bubble")).toBe("2"));
  tab("1")?.focus();
  flush();
  tab("2")?.focus();
  flush();
  const rest = left("1");
  const after = left("2");

  pull(500);
  expect(left("1")).toBe(rest);
  expect(left("2")).not.toBe(after);
  await waitFor(() => expect(mounted.emulators.made.get("2")).toBeDefined());
  mounted.emulators.made.get("2")?.focus();
  flush();
  mounted.emulators.made.get("2")?.type(new TextEncoder().encode("q"));
  await waitFor(() => expect(writes(mounted).map(call => call.params)).toEqual([expect.objectContaining({ id: "2" })]));
});

it("u12649d_focus_follows_the_incarnation_or_leaves_with_it", async () => {
  const mounted = await mountBubbles("a", [A, B, C]);

  await waitFor(() => expect(shown()).toEqual({ 1: "cargo test", 2: "zsh" }));
  const ended = mounted.emulators.made.get("1");

  fireEvent.click(needTab("1"));
  flush();
  ended?.focus();
  flush();
  await restart(mounted);
  await waitFor(() => expect(shown()).toEqual({ 1: "zsh" }));
  await waitFor(() => expect(document.activeElement?.closest("[data-bubble]")?.getAttribute("data-bubble")).toBe("1"));
  expect(ended?.disposed).toBe(true);
});

it("u12649b_input_before_and_during_a_restart_reaches_only_its_own_shell", async () => {
  placesStorage("/p").write({ 1: { x: 16, y: 16, w: 600, h: 300, min: false }, 2: { x: 32, y: 32, w: 600, h: 300, min: true } });
  const mounted = await mountBubbles("a", [A, B, C]);

  await waitFor(() => expect(shown()).toEqual({ 1: "cargo test", 2: "zsh" }));
  const first = mounted.emulators.made.get("1");

  fireEvent.click(needTab("1"));
  flush();
  await waitFor(() => {
    first?.focus();
    flush();
    first?.type(new TextEncoder().encode("a"));
    expect(writes(mounted).map(call => call.params)).toEqual([expect.objectContaining({ id: "1" })]);
  }, { timeout: 5000, interval: 100 });

  let release: (listed: typeof AFTER) => void = () => {};

  mounted.app.handlers["terminal.list"] = () => new Promise(resolve => { release = resolve; });
  mounted.app.emit(event({ name: "terminal.changed" }));
  await waitFor(() => expect(mounted.connected.rail.terminalsSettling()).toBe(true));
  first?.type(new TextEncoder().encode("b"));
  mounted.emulators.made.get("2")?.focus();
  flush();
  mounted.emulators.made.get("2")?.type(new TextEncoder().encode("c"));
  await new Promise(resolve => setTimeout(resolve, 50));
  const sent = writes(mounted).length;

  expect(sent).toBeGreaterThan(0);
  expect(writes(mounted).map(call => call.params)).toEqual(Array(writes(mounted).length).fill(expect.objectContaining({ id: "1" })));

  release(AFTER);
  await waitFor(() => expect(mounted.connected.rail.terminalsSettling()).toBe(false));
  await waitFor(() => expect(shown()).toEqual({ 1: "zsh" }));
  expect(writes(mounted).map(call => call.params)).toEqual(Array(writes(mounted).length).fill(expect.objectContaining({ id: "1" })));
});
