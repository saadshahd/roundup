import { cleanup, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it } from "vitest";
import { flush } from "solid-js";
import { event, info } from "../testing/nodes";
import { mountBubbles, TERMINALS } from "./bubblesFixture";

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

beforeEach(() => { window.localStorage.clear(); });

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

it("u12649c_no_kept_terminal_id_names_another_terminal_after_a_restart", async () => {
  const mounted = await mountBubbles("a", [A, B, C]);

  await waitFor(() => expect(shown()).toEqual({ 1: "cargo test", 2: "zsh" }));
  await restart(mounted);
  await waitFor(() => expect(shown()).toEqual({ 1: "zsh" }));
  expect([...document.querySelectorAll(".terminal-tab")].map(tab => tab.getAttribute("aria-label"))).toEqual(["zsh"]);
  expect(mounted.connected.rail.selected()).toBe("a");
  expect(mounted.connected.rail.terminalExit("1")).toBeNull();
  expect(mounted.connected.rail.terminalExit("2")).toBeNull();
});

it("u12649d_focus_follows_the_incarnation_or_leaves_with_it", async () => {
  const mounted = await mountBubbles("a", [A, B, C]);

  await waitFor(() => expect(shown()).toEqual({ 1: "cargo test", 2: "zsh" }));
  const ended = mounted.emulators.made.get("1");

  ended?.focus();
  flush();
  await restart(mounted);
  await waitFor(() => expect(shown()).toEqual({ 1: "zsh" }));
  await waitFor(() => expect(document.activeElement?.closest("[data-bubble]")?.getAttribute("data-bubble")).toBe("1"));
  expect(ended?.disposed).toBe(true);
});
