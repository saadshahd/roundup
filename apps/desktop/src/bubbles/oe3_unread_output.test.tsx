import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import { agent, event, info, workstream } from "../testing/nodes";
import { present, viewedTerminal } from "../testing/viewFrames";
import { lazyXtermEmulators } from "../terminal/lazyEmulator";
import { mountBubbles } from "./bubblesFixture";
import { copy } from "./copy";

const TREE = [agent("a", "working", "busy"), workstream("other", { order: 1 })];

const run = (id: string, over: Partial<TerminalInfo> = {}) => info(id, { owner: "a", title: `run ${id}`, ...over });

const tab = (id: string) => document.querySelector<HTMLElement>(`.terminal-tab[data-bubble="${id}"]`);

const dots = () => [...document.querySelectorAll<HTMLElement>(".terminal-tab")].flatMap(each => each.querySelector(`[aria-label="${copy.unseenOutput}"]`) ? [each.dataset.bubble] : []);

const toggle = (id: string) => { fireEvent.click(present(tab(id))); flush(); };

const mount = async (selected: string, terminals: TerminalInfo[]) => {
  const views = new Map(["1", "2", "9"].map(id => [id, viewedTerminal(id, { cols: 40, rows: 5, lines: ["one"] })]));
  const mounted = await mountBubbles(selected, terminals, TREE, true, app => { for (const view of views.values()) view.serve(app); }, lazyXtermEmulators());
  const { app, connected } = mounted;

  return {
    ...mounted,
    printed: (id: string) => { app.emit(event({ name: "terminal.printed", data: { id } })); flush(); },
    list: async (next: TerminalInfo[]) => { mounted.setListed(next); await connected.rail.refresh({ terminals: true }); flush(); },
    select: async (id: string) => { connected.rail.select(id); flush(); await waitFor(() => expect(tab("1") !== null).toBe(id === "a")); },
    reading: (id: string) => app.outputSubscriptions.some(each => each.id === id && !each.released),
    consumed: (id: string) => app.outputSubscriptions.some(each => each.id === id && each.consumed.length > 0),
  };
};

beforeEach(() => {
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} }));
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  localStorage.clear();
  delete window.__ROUNDUP_ONE_ENGINE__;
});

describe.each([true, false])("OE3 unread output, one engine %s", (on) => {
  beforeEach(() => { window.__ROUNDUP_ONE_ENGINE__ = on; });

  it("oe3_a_hidden_terminal_has_no_reader_and_its_printed_event_marks_its_tab_until_viewed", async () => {
    const mounted = await mount("other", [run("1"), run("2")]);

    expect(mounted.app.outputSubscriptions).toEqual([]);
    mounted.printed("1");
    await mounted.select("a");
    await waitFor(() => expect(dots()).toEqual(["1"]));

    toggle("1");
    await waitFor(() => expect(dots()).toEqual([]));

    toggle("1");
    await mounted.list([run("1"), run("2", { title: "renamed" })]);
    expect(dots()).toEqual([]);

    await mounted.select("other");
    await waitFor(() => expect(mounted.reading("1")).toBe(false));
    mounted.printed("1");
    await mounted.select("a");
    await waitFor(() => expect(dots()).toEqual(["1"]));
  });

  it("oe3_a_terminal_listed_as_printed_is_marked_and_stays_marked_once_its_folded_bubble_reads_it", async () => {
    const mounted = await mount("a", [run("1", { printed: true }), run("2")]);

    await waitFor(() => expect(dots()).toEqual(["1"]));
    await waitFor(() => expect(mounted.reading("1")).toBe(true));

    await mounted.list([run("1"), run("2")]);
    expect(dots()).toEqual(["1"]);

    await mounted.list([run("1"), run("2", { printed: true })]);
    expect(dots()).toEqual(["1", "2"]);
  });

  it("oe3_a_printed_event_or_list_for_the_terminal_on_screen_marks_nothing_now_or_once_folded", async () => {
    const mounted = await mount("a", [run("1"), run("2")]);

    await waitFor(() => expect(tab("1")).not.toBeNull());
    toggle("1");
    mounted.printed("1");
    expect(dots()).toEqual([]);

    await mounted.list([run("1", { printed: true }), run("2")]);
    expect(dots()).toEqual([]);

    toggle("1");
    expect(tab("1")?.getAttribute("aria-pressed")).toBe("false");
    expect(dots()).toEqual([]);
  });

  it("oe3_an_ended_terminal_keeps_its_mark_and_gains_none", async () => {
    const mounted = await mount("a", [run("1", { printed: true }), run("2")]);
    const ended = { running: false, exit_code: 0 };

    await waitFor(() => expect(dots()).toEqual(["1"]));
    await mounted.list([run("1", ended), run("2", { ...ended, printed: true })]);
    expect(dots()).toEqual(["1"]);
  });

  it("oe3_a_folded_bubble_is_marked_by_new_output_and_not_by_the_screen_it_starts_with", async () => {
    const mounted = await mount("a", [run("1"), run("2")]);

    await waitFor(() => expect(mounted.reading("1")).toBe(true));
    await waitFor(() => expect(on ? mounted.consumed("1") : mounted.app.calls.some(call => call.method === "terminal.snapshot")).toBe(true));
    expect(dots()).toEqual([]);

    mounted.app.emitOutput("1", on ? present(mounted.app.views.get("1")).frame() : "building");
    await waitFor(() => expect(dots()).toEqual(["1"]));
  });
});

it("oe3_a_new_terminal_that_printed_is_marked_in_the_background_and_not_when_the_user_opens_it", async () => {
  const mounted = await mountBubbles("a", [run("1")], TREE);

  await waitFor(() => expect(tab("1")).not.toBeNull());
  mounted.app.handlers["terminal.open"] = () => {
    mounted.setListed([run("1"), run("2", { printed: true }), run("9", { printed: true })]);
    queueMicrotask(() => mounted.app.emit(event({ name: "terminal.changed" })));

    return { terminal_id: "9" };
  };

  fireEvent.click(present(document.querySelector(`button[aria-label="${copy.newTerminal}"]`)));
  await waitFor(() => expect(tab("9")?.getAttribute("aria-pressed")).toBe("true"));
  await waitFor(() => expect(dots()).toEqual(["2"]));
});
