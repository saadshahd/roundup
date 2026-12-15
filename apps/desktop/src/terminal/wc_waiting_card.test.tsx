import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, describe, expect, it } from "vitest";
import type { WaitingRecord } from "@contracts/WaitingRecord";
import type { RailNode } from "@contracts/agent/RailNode";
import { agent, event, info } from "../testing/nodes";
import { callsTo, mountPane, subscribed } from "./paneHarness";

afterEach(cleanup);

const waiting = (label: string, since = 1): RailNode => agent("a", "needs-you", label, { terminal_id: "t-a", status: { kind: "needs-you", label, since, finished: "0" } });

const mount = async (tree: RailNode[], terminals = [info("t-a")]) => {
  const mounted = await mountPane(tree, terminals);

  mounted.connected.rail.select("a");
  flush();
  await subscribed(mounted.app, "t-a");

  return { ...mounted, tree };
};

const shown = (kind: "card" | "pill") => document.querySelector(`[data-waiting="${kind}"]`) !== null;

const change = (mounted: Awaited<ReturnType<typeof mount>>, next: RailNode) => {
  mounted.tree[0] = next;
  mounted.app.emit(event({ name: "rail.changed" }));
};

const recorded = (record: WaitingRecord, label = "asks: label"): RailNode => agent("a", "needs-you", label, { terminal_id: "t-a", status: { kind: "needs-you", label, since: 1, finished: "0", waiting: record } });

describe("wc the waiting card", () => {
  it("wc1_a_waiting_agent_s_terminal_shows_one_card_in_reading_order", async () => {
    await mount([recorded({ weight: "quick", ask: "Run rm -rf?", keys: ["y", "n"], was_doing: "cleaning" })]);

    const card = await screen.findByRole("region", { name: "a is waiting" });
    const text = card.textContent ?? "";

    expect(text.indexOf("Quick")).toBeLessThan(text.indexOf("Run rm -rf?"));
    expect(text.indexOf("Run rm -rf?")).toBeLessThan(text.indexOf("y / n"));
  });

  it("wc1_the_card_shows_no_was_doing_line", async () => {
    await mount([recorded({ weight: "deep", ask: "Run it?", was_doing: "cleaning up" })]);

    const card = await screen.findByRole("region", { name: "a is waiting" });

    expect(within(card).getAllByRole("paragraph")).toHaveLength(1);
  });

  it("wc1_a_missing_field_leaves_no_line", async () => {
    await mount([recorded({ weight: "deep" }, "")]);

    const card = await screen.findByRole("region", { name: "a is waiting" });

    expect(within(card).queryAllByRole("paragraph")).toEqual([]);
  });

  it("wc3_the_card_collapses_to_a_pill_showing_the_ask_and_restores", async () => {
    await mount([waiting("asks: Run it?")]);

    fireEvent.click(await screen.findByRole("button", { name: "Collapse" }));
    expect(shown("card")).toBe(false);

    fireEvent.click(screen.getByRole("button", { name: "Run it?" }));
    expect(shown("card")).toBe(true);
  });

  it("wc3_the_card_clears_when_the_agent_leaves_needs_you", async () => {
    const mounted = await mount([waiting("asks: Run it?")]);

    await screen.findByRole("region", { name: "a is waiting" });
    change(mounted, agent("a", "working", "busy", { terminal_id: "t-a" }));
    await waitFor(() => { expect(shown("card")).toBe(false); });
  });

  it("wc3_a_revision_replaces_the_text_in_the_same_frame", async () => {
    const mounted = await mount([waiting("asks: first?")]);

    fireEvent.click(await screen.findByRole("button", { name: "Collapse" }));
    change(mounted, waiting("asks: second?", 1));
    await waitFor(() => { expect(shown("pill")).toBe(true); });
  });

  it("wc3_the_fold_does_not_carry_to_a_later_wait", async () => {
    const mounted = await mount([waiting("asks: Run it?", 1)]);

    fireEvent.click(await screen.findByRole("button", { name: "Collapse" }));
    change(mounted, waiting("asks: Again?", 2));
    await waitFor(() => { expect(shown("card")).toBe(true); });
  });

  it("wc4_showing_collapsing_and_clearing_the_card_sends_no_terminal_resize", async () => {
    const mounted = await mount([waiting("asks: Run it?")]);
    const before = callsTo(mounted.app, "terminal.resize").length;

    fireEvent.click(await screen.findByRole("button", { name: "Collapse" }));
    fireEvent.click(screen.getByRole("button", { name: "Run it?" }));
    change(mounted, agent("a", "idle", "done", { terminal_id: "t-a" }));
    flush();

    expect(callsTo(mounted.app, "terminal.resize")).toHaveLength(before);
  });

  it("wc5_arrival_leaves_focus_in_the_terminal", async () => {
    await mount([waiting("asks: Run it?")]);

    const card = await screen.findByRole("region", { name: "a is waiting" });

    expect(card.contains(document.activeElement)).toBe(false);
  });

  it("wc5_keys_typed_while_the_card_shows_reach_the_terminal", async () => {
    const mounted = await mount([waiting("asks: Run it?")]);

    await screen.findByRole("region", { name: "a is waiting" });
    mounted.emulators.get("t-a")?.type(new TextEncoder().encode("y"));
    await waitFor(() => { expect(callsTo(mounted.app, "terminal.write")).toHaveLength(1); });
  });

  it("wc5_showing_the_card_makes_no_rpc_call", async () => {
    const mounted = await mount([waiting("asks: Run it?")]);

    await screen.findByRole("region", { name: "a is waiting" });
    expect(callsTo(mounted.app, "terminal.write")).toEqual([]);
    expect(mounted.app.calls.filter(call => /write|permission|answer|send|command/.test(call.method))).toEqual([]);
  });

  it("wc6_collapse_and_restore_keep_focus_in_the_pane", async () => {
    await mount([waiting("asks")]);

    const collapse = await screen.findByRole("button", { name: "Collapse" });

    collapse.focus();
    fireEvent.click(collapse);
    expect(document.activeElement).toBe(document.querySelector('[data-waiting="pill"]'));

    if (document.activeElement instanceof HTMLElement) document.activeElement.click();
    expect(document.activeElement).toBe(await screen.findByRole("button", { name: "Collapse" }));
  });
});
