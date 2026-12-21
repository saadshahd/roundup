import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import { RequestedApp as App } from "../testing/requestedApp";
import { createFakeApp } from "../testing/fakeApp";
import { agent, door } from "../testing/nodes";
import type { RailNode } from "@contracts/agent/RailNode";
import type { ConnectedProject } from "../state/connectedProject";
import type { OpenRequest } from "../window/nativeOpen";
import { saveAppSettings } from "../settings/preferences";
import { readFileSync } from "node:fs";
import { walkSteps } from "./walkSteps";
import { copy } from "./copy";
import { AGENT, findPadRow, openPad, openShelf, padOf } from "./padsFixture";

afterEach(() => { cleanup(); localStorage.clear(); sessionStorage.clear(); vi.restoreAllMocks(); });

import { padRow } from "../testing/rowPatchRig";

const KEY = "project-0000000000000000";

const TEXT = (n: number) => Array.from({ length: n }, (_, i) => `# Part ${i + 1}\nBody ${i + 1}`).join("\n\n");

/** A Project "/project" holding `nodes` (Agent `chosen` by default) and the Pads `notes` and `plan` (3 steps each) unless `pads` gives other text; `click` is a plain click on a walk link of a Pad, from a Terminal. */
const mount = async ({ pads: texts = {}, nodes = [agent("chosen", "idle", "ready")] }: { pads?: Record<string, string>; nodes?: RailNode[] } = {}) => {
  const app = createFakeApp();
  app.add("/project");
  const pads = new Map([["notes", TEXT(3)], ["plan", TEXT(3)], ...Object.entries(texts)]);
  app.handlers["rail.tree"] = () => nodes;
  app.handlers["terminal.list"] = () => [];
  // SAFETY: the Message reply is unread.
  app.handlers["message.send"] = () => ({}) as never;
  app.handlers["link.read"] = params => {
    // SAFETY: link.read params always carry the url.
    const name = decodeURIComponent(new URL((params as { url: string }).url).pathname.slice(1));
    const text = pads.get(name);

    if (text === undefined) throw new Error(`not found: pad ${name}`);

    // SAFETY: link.read params always carry the url.
    const heading = new URL((params as { url: string }).url).hash.slice(1);

    // SAFETY: the walk reads only `pad.text`.
    return { kind: "pad", id: name, pad: { name, text }, section: heading ? { heading: decodeURIComponent(heading) } : null } as never;
  };

  app.handlers["pad.list"] = () => [];
  // SAFETY: the pick result carries the Pad row and the Doors it reached.
  app.handlers["pad.pick"] = params => ({ pad: padRow((params as { name: string }).name, { picks: [] }), doors: [{ id: "chosen", name: "chosen" }] }) as never;
  app.handlers["pad.read"] = params => {
    // SAFETY: pad.read params always carry the name.
    const name = (params as { name: string }).name;

    // SAFETY: the Pad view reads only the fields `padOf` fills.
    return { ...padOf(name, AGENT, pads.get(name) ?? ""), name } as never;
  };

  let receive: ((request: OpenRequest) => void) | undefined;


  // SAFETY: the App's listener takes an OpenRequest, a NativeOpen that may carry a surface.
  app.onNativeOpen = listener => {
    // SAFETY: every request the listener gets is an OpenRequest.
    receive = listener as typeof receive;

    return () => {};
  };

  let connected: ConnectedProject | undefined;
  render(() => <App app={app} reducedMotion={() => true} clock={() => 0} prepareIdle={open => { connected = open; }} />);
  await waitFor(() => expect(connected).toBeDefined());
  await waitFor(() => expect(receive).toBeDefined());

  if (connected === undefined || receive === undefined) throw new Error("the App did not connect");

  const open = receive;
  const project = connected;

  /** A plain click on a walk link of `pad`; with `terminal`, the click lands in that Terminal, which holds focus. */
  const click = (pad: string, terminal?: string) => {
    if (terminal !== undefined) {
      const screen = document.body.appendChild(document.createElement("div"));
      screen.dataset.terminal = terminal;
      screen.tabIndex = 0;
      screen.focus();
    }

    open({ kind: "link", url: `roundup://walk/${pad}?project=${KEY}`, surface: "/project" });
  };

  // SAFETY: message.send params always carry `to` and `body`.
  return { app, connected: project, click, open, picks: () => app.calls.filter(call => call.method === "pad.pick").map(call => call.params as { name: string; body: string }), messages: () => app.calls.filter(call => call.method === "message.send").map(call => call.params as { to: string; body: string }) };
};

const walkEl = () => document.querySelector<HTMLElement>("[data-walk]");

/** The open walk, once it shows. */
const shown = () => waitFor(() => {
  const found = walkEl();

  if (!found) throw new Error("no walk is open");

  return found;
});

/** The step the open walk shows, of its steps. */
const step = async () => {
  const walk = await shown();

  return [Number(walk.dataset.step), Number(walk.dataset.steps)];
};

it("pw1_a_pad_splits_into_steps_at_its_section_level", () => {
  const titles = (text: string) => walkSteps(text, "p").map(s => s.title);
  expect(walkSteps("# Title\n## A\none\n### sub\n## B\ntwo", "p").map(s => [s.title, s.text])).toEqual([["A", "one\n### sub"], ["B", "two"]]);
  expect(titles("# A\none\n# B\ntwo")).toEqual(["A", "B"]);
  expect(walkSteps("intro\n# A\none\n# B\ntwo", "p").map(s => [s.title, s.text])).toEqual([["Overview", "intro"], ["A", "one"], ["B", "two"]]);
  expect(walkSteps("just text\n## deeper\n### deepest", "p").map(s => [s.title, s.text])).toEqual([["p", "just text\n## deeper\n### deepest"]]);
  expect(titles("# Why `mac` stays **over** [it](u)\nx\n# B")).toEqual(["Why mac stays over it", "B"]);
  expect(titles("# A\n```\n# not a heading\n```\n~~~\n# nor this\n~~~\n# B")).toEqual(["A", "B"]);
  expect(titles("# T\n```\n## x\n## y\n```\n## A\n## B")).toEqual(["Overview", "A", "B"]);
});

it("pw2_one_click_on_a_walk_link_opens_step_1", async () => {
  const m = await mount();
  m.click("notes");
  expect(await step()).toEqual([1, 3]);
  expect(m.app.calls.filter(call => call.method === "link.read").map(call => call.params)).toEqual([{ url: `roundup://walk/notes?project=${KEY}` }]);
});

it("pw2_a_walk_link_of_a_missing_pad_opens_no_walk", async () => {
  vi.spyOn(console, "warn").mockImplementation(() => {});
  const m = await mount();
  m.click("gone");
  await waitFor(() => expect(m.app.calls.some(call => call.method === "link.read")).toBe(true));
  expect(walkEl()).toBeNull();
});

it("pw3_keys_and_clicks_move_one_step", async () => {
  const m = await mount();
  m.click("notes");
  const walk = await shown();
  fireEvent.keyDown(walk, { key: "ArrowLeft" });
  expect(await step()).toEqual([1, 3]);
  fireEvent.keyDown(walk, { key: "ArrowRight" });
  expect(await step()).toEqual([2, 3]);
  fireEvent.click(screen.getByRole("button", { name: "Next" }));
  expect(await step()).toEqual([3, 3]);
  fireEvent.keyDown(walk, { key: "ArrowRight" });
  expect(await step()).toEqual([3, 3]);
  fireEvent.keyDown(walk, { key: "ArrowLeft" });
  expect(await step()).toEqual([2, 3]);
  screen.getByRole("button", { name: "Back" }).focus();
  fireEvent.click(screen.getByRole("button", { name: "Back" }));
  expect(await step()).toEqual([1, 3]);
  await waitFor(() => expect(document.activeElement).toBe(walk));
  expect(m.messages()).toEqual([]);
});

it("u8081_a_click_in_a_strip_moves_one_step", async () => {
  const m = await mount();
  m.click("notes");
  await shown();
  const area = document.querySelector<HTMLElement>(".walk-main");

  if (!area) throw new Error("no step area");

  vi.spyOn(area, "getBoundingClientRect").mockReturnValue({ left: 0, right: 1000, top: 0, bottom: 600, width: 1000, height: 600, x: 0, y: 0, toJSON: () => ({}) });
  fireEvent.click(area, { clientX: 990 });
  expect(await step()).toEqual([2, 3]);
  fireEvent.click(area, { clientX: 10 });
  expect(await step()).toEqual([1, 3]);
  fireEvent.click(area, { clientX: 500 });
  expect(await step()).toEqual([1, 3]);
});

it("u8081_the_last_steps_right_margin_does_not_finish", async () => {
  const m = await mount();
  m.click("notes");
  const walk = await shown();
  fireEvent.keyDown(walk, { key: "ArrowRight" });
  fireEvent.keyDown(walk, { key: "ArrowRight" });
  expect(await step()).toEqual([3, 3]);
  const area = document.querySelector<HTMLElement>(".walk-main");

  if (!area) throw new Error("no step area");

  vi.spyOn(area, "getBoundingClientRect").mockReturnValue({ left: 0, right: 1000, top: 0, bottom: 600, width: 1000, height: 600, x: 0, y: 0, toJSON: () => ({}) });
  fireEvent.click(area, { clientX: 990 });
  expect(m.messages()).toEqual([]);
  expect(walkEl()).not.toBeNull();
  fireEvent.keyDown(walk, { key: "ArrowLeft" });
  fireEvent.keyDown(walk, { key: "ArrowLeft" });
  expect(await step()).toEqual([1, 3]);
});

it("u8081_step_1_has_no_back_control", async () => {
  const m = await mount();
  m.click("notes");
  await shown();
  expect(screen.queryByRole("button", { name: copy.back })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: copy.walkNext }));
  expect(await step()).toEqual([2, 3]);
  expect(screen.getByRole("button", { name: copy.back })).toBeDefined();
});

it("u8081_the_last_steps_control_is_finish", async () => {
  const m = await mount();
  m.click("notes");
  const walk = await shown();
  fireEvent.keyDown(walk, { key: "ArrowRight" });
  fireEvent.keyDown(walk, { key: "ArrowRight" });
  expect(await step()).toEqual([3, 3]);
  expect(screen.getByRole("button", { name: copy.walkFinish })).toBeDefined();
  expect(screen.queryByRole("button", { name: copy.walkNext })).toBeNull();
});

it("u8081_finish_closes_the_pad_and_focuses_the_centre", async () => {
  const m = await mount();
  m.click("notes", "t-chosen");
  const walk = await shown();
  fireEvent.keyDown(walk, { key: "ArrowRight" });
  fireEvent.keyDown(walk, { key: "ArrowRight" });
  fireEvent.click(screen.getByRole("button", { name: "Finish" }));
  await waitFor(() => expect(walkEl()).toBeNull());
  expect(m.connected.rail.selected()).toBe("chosen");
  cleanup();

  await openShelf([padOf("plan", AGENT, TEXT(2))]);
  await openFromList("plan");
  fireEvent.click(await screen.findByRole("button", { name: "Next" }));
  (await screen.findByRole("button", { name: "Finish" })).focus();
  fireEvent.click(screen.getByRole("button", { name: "Finish" }));
  await waitFor(() => expect(walkEl()).toBeNull());
});

it("u8081_the_walk_has_no_key_hint_text", async () => {
  const m = await mount();
  m.click("notes");
  const walk = await shown();
  expect(walk.querySelector("footer, .walk-keys")).toBeNull();
});

it("u8081c_a_one_step_walk_shows_no_walk_chrome", async () => {
  await openShelf([padOf("solo", AGENT, "# Only\nbody")]);
  await openFromList("solo");
  const walk = await shown();
  expect(walk.querySelector("nav, h2")).toBeNull();
  expect(within(walk).queryByRole("button", { name: new RegExp(`^(${copy.walkNext}|${copy.walkFinish})$`) })).toBeNull();
  cleanup();

  const m = await mount({ pads: { solo: "# Only\nbody" } });
  m.click("solo");
  await shown();
  expect(screen.getByRole("button", { name: copy.walkFinish })).toBeDefined();
});

it("u8081c_a_walk_shows_no_n_of_m_beside_the_step", async () => {
  const m = await mount();
  m.click("notes");
  const walk = await shown();
  fireEvent.click(await screen.findByRole("button", { name: "Part 2" }));
  await step();
  expect(walk.querySelector(".walk-name, .walk-count")).toBeNull();
});

it("pw4_the_step_survives_a_restart_per_pad", async () => {
  const first = await mount();
  first.click("notes");
  fireEvent.click(await screen.findByRole("button", { name: "Next" }));
  fireEvent.click(await screen.findByRole("button", { name: "Next" }));
  expect(await step()).toEqual([3, 3]);
  cleanup();
  const second = await mount();
  second.click("plan");
  fireEvent.click(await screen.findByRole("button", { name: "Next" }));
  expect(await step()).toEqual([2, 3]);
  cleanup();

  const third = await mount();
  third.click("notes");
  expect(await step()).toEqual([3, 3]);
  cleanup();

  const fourth = await mount();
  fourth.click("plan");
  expect(await step()).toEqual([2, 3]);
  fireEvent.click(await screen.findByRole("button", { name: "Next" }));
  fireEvent.click(await screen.findByRole("button", { name: "Finish" }));
  await waitFor(() => expect(walkEl()).toBeNull());
  cleanup();

  const fifth = await mount();
  fifth.click("plan");
  expect(await step()).toEqual([1, 3]);
  cleanup();

  const shrunk = await mount({ pads: { notes: TEXT(2) } });
  shrunk.click("notes");
  expect(await step()).toEqual([2, 2]);
});

it("pw5_finish_focuses_the_senders_terminal_and_sends_one_message", async () => {
  const m = await mount();
  m.click("notes", "t-chosen");
  const walk = await shown();
  fireEvent.keyDown(walk, { key: "ArrowRight" });
  fireEvent.keyDown(walk, { key: "ArrowRight" });
  expect(await step()).toEqual([3, 3]);
  fireEvent.click(screen.getByRole("button", { name: "Finish" }));
  await waitFor(() => expect(m.connected.rail.selected()).toBe("chosen"));
  expect(m.messages().map(message => message.to)).toEqual(["chosen"]);
  expect(m.messages()[0]?.body).toContain(`roundup://walk/notes?project=${KEY}`);
  await waitFor(() => expect(walkEl()).toBeNull());

  m.click("notes", "t-chosen");
  const again = await shown();
  fireEvent.keyDown(again, { key: "ArrowRight" });
  fireEvent.keyDown(again, { key: "ArrowRight" });
  fireEvent.keyDown(again, { key: "Enter" });
  await waitFor(() => expect(m.messages()).toHaveLength(2));
});

it("pw5_a_walk_from_the_doors_terminal_finishes_there", async () => {
  const m = await mount({ nodes: [door("door", "idle", "ready")] });
  m.click("notes", "t-door");
  const walk = await shown();
  fireEvent.keyDown(walk, { key: "ArrowRight" });
  fireEvent.keyDown(walk, { key: "ArrowRight" });
  fireEvent.keyDown(walk, { key: "Enter" });
  await waitFor(() => expect(m.connected.rail.selected()).toBe("door"));
  expect(m.messages().map(message => message.to)).toEqual(["door"]);
});

it("pw5_a_walk_opened_without_a_link_closes_returns_focus_and_sends_nothing", async () => {
  const m = await mount();
  const before = document.body.appendChild(document.createElement("button"));
  before.focus();
  m.click("notes");
  const walk = await shown();
  fireEvent.keyDown(walk, { key: "ArrowRight" });
  fireEvent.keyDown(walk, { key: "ArrowRight" });
  fireEvent.keyDown(walk, { key: "Enter" });
  await waitFor(() => expect(walkEl()).toBeNull());
  expect(m.messages()).toEqual([]);
  await waitFor(() => expect(document.activeElement).toBe(before));
});

it("pw7_finish_with_the_sender_gone_returns_focus_and_sends_nothing", async () => {
  const nodes = [agent("chosen", "idle", "ready"), agent("other", "idle", "ready")];
  const m = await mount({ nodes });
  m.click("notes", "t-chosen");
  const before = document.activeElement;
  const walk = await shown();
  fireEvent.keyDown(walk, { key: "ArrowRight" });
  nodes.splice(0, 1);
  // SAFETY: the rail reads only the event name.
  m.app.emit({ actor: { kind: "user", id: "you", parent: null }, name: "rail.changed" } as never);
  await waitFor(() => expect(m.connected.rail.nodes.some(node => node.id === "chosen")).toBe(false));
  fireEvent.keyDown(walk, { key: "ArrowRight" });
  fireEvent.keyDown(walk, { key: "Enter" });
  await waitFor(() => expect(walkEl()).toBeNull());
  expect(m.messages()).toEqual([]);
  expect(m.connected.rail.selected()).not.toBe("chosen");
  await waitFor(() => expect(document.activeElement).toBe(before));
});

it("pw6_the_walk_has_no_answer_box", async () => {
  const m = await mount();
  m.click("notes");
  const walk = await shown();
  expect(walk.querySelectorAll("textarea, input, [contenteditable=true], [role=textbox]")).toHaveLength(0);
  expect(m.messages()).toEqual([]);
});

it("pw8_the_outline_lists_every_step_and_opens_one", async () => {
  const m = await mount();
  m.click("notes");
  await shown();
  const items = () => screen.getAllByRole("button", { name: /Part \d/ });
  const at = (index: number) => items().at(index) ?? screen.getByRole("button", { name: "missing" });
  expect(items().map(item => item.textContent)).toEqual(["Part 1", "Part 2", "Part 3"]);
  expect(items().map(item => item.getAttribute("aria-current"))).toEqual(["step", null, null]);
  fireEvent.click(at(2));
  expect(await step()).toEqual([3, 3]);
  expect(items().map(item => item.getAttribute("aria-current"))).toEqual([null, null, "step"]);
  expect(at(0).hasAttribute("data-done")).toBe(true);
});

it("u8080a_a_title_keeps_its_code_and_bold", async () => {
  const m = await mount({ pads: { fmt: "# One\n\n## Why `mac` stays **over**\nx\n\n## Two\ny\n\n## Three\nz" } });
  m.click("fmt");
  await shown();
  fireEvent.click(await screen.findByRole("button", { name: "Why mac stays over" }));
  const walk = await shown();
  await screen.findByRole("heading", { name: "Why mac stays over" });
  await screen.findByRole("button", { name: "Why mac stays over" });
  expect(walk.querySelector(".walk-item code")).not.toBeNull();
  expect(walk.querySelector(".walk-item strong")).not.toBeNull();
  expect(walk.querySelector(".walk-title code")).not.toBeNull();
  expect(walk.querySelector(".walk-title strong")).not.toBeNull();
});

it("u8080a_a_heading_link_shows_its_words_and_no_anchor", async () => {
  const m = await mount({ pads: { lnk: "## See [the docs](https://example.com) now\nx\n\n## Two\ny" } });
  m.click("lnk");
  const walk = await shown();
  await screen.findByRole("button", { name: "See the docs now" });
  await screen.findByRole("heading", { name: "See the docs now" });
  expect(walk.querySelector(".walk-outline a, .walk-title a")).toBeNull();
});

it("u8080a_a_long_title_keeps_its_whole_name_and_tooltip", async () => {
  const long = "Cause A: red main on advisories (main red 17:55 to 19:01Z) with a very long tail that cannot fit";
  vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockReturnValue(40);
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(36);
  const m = await mount({ pads: { cut: `## ${long}\nx\n\n## Two\ny` } });
  m.click("cut");
  await shown();
  const row = await screen.findByRole("button", { name: long });
  fireEvent.pointerEnter(row, { pointerType: "mouse", clientX: 0, clientY: 0 });
  fireEvent.focusIn(row);
  await screen.findByRole("tooltip", { name: long });
});

it("u8080a_the_current_row_is_marked_and_no_row_is_numbered", async () => {
  const m = await mount();
  m.click("notes");
  const walk = await shown();
  fireEvent.click(await screen.findByRole("button", { name: "Part 2" }));
  await step();
  const rows = [...walk.querySelectorAll<HTMLElement>(".walk-item")];
  expect(rows.map(row => row.getAttribute("aria-current"))).toEqual([null, "step", null]);
  expect(rows.map(row => /\d/.test(row.querySelector(".walk-mark")?.textContent ?? ""))).toEqual([false, false, false]);
  expect(rows.map(row => row.querySelector(".walk-mark")?.textContent)).toEqual(["", "", ""]);
});

it("pw8_a_narrow_pane_folds_the_outline_into_one_row", async () => {
  const watchers: { target: Element; run: () => void }[] = [];
  vi.stubGlobal("ResizeObserver", class {
    constructor(private run: () => void) {}
    observe(target: Element) { watchers.push({ target, run: this.run }); }
    unobserve() {}
    disconnect() {}
  });
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockImplementation(() => 400);
  const m = await mount();
  m.click("notes");
  const walk = await shown();
  await waitFor(() => expect(watchers.some(watcher => watcher.target === walk)).toBe(true));
  watchers.filter(watcher => watcher.target === walk).forEach(watcher => watcher.run());
  const row = await screen.findByRole("button", { name: "Step 1 of 3 · Part 1" });
  fireEvent.click(row);
  fireEvent.click(await screen.findByRole("button", { name: "Part 2" }));
  expect(await step()).toEqual([2, 3]);
  await screen.findByRole("button", { name: "Step 2 of 3 · Part 2" });
});

it("pw9_a_step_is_drawn_by_the_pads_readonly_editor_at_the_pad_width", async () => {
  const body = "# One\n> [!NOTE]\n> careful\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n1. first\n2. second\n\n# Two\nx";
  const m = await mount({ pads: { rich: body } });
  m.click("rich");
  const walk = await shown();
  await waitFor(() => expect(walk.querySelector(".pad-readonly .ProseMirror")).not.toBeNull());
  expect(walk.querySelector(".ProseMirror")?.getAttribute("contenteditable")).toBe("false");
  await waitFor(() => expect(walk.querySelector(".ProseMirror table, .ProseMirror .milkdown-table-block")).not.toBeNull());
  expect(walk.querySelector(".ProseMirror ol")).not.toBeNull();
  expect(walk.querySelector(".ProseMirror [data-callout], .ProseMirror .callout, .ProseMirror blockquote")).not.toBeNull();
  expect(walk.querySelectorAll("textarea, [contenteditable=true]")).toHaveLength(0);
  const column = () => walk.querySelector("[data-pad-width]")?.getAttribute("data-pad-width");
  expect(column()).toBe("wide");

  for (const width of ["narrow", "full", "wide"] as const) {
    await saveAppSettings({ padWidth: width });
    await waitFor(() => expect(column()).toBe(width));
  }

  // The column is the element carrying data-pad-width, so a width rule must match it for the setting to take effect.
  const css = readFileSync("src/pads/styles.css", "utf8");

  for (const width of ["narrow", "wide", "full"]) expect(css).toContain(`.walk-main[data-pad-width="${width}"]`);
});

it("pw10_a_long_step_scrolls_and_fades_while_more_is_below", async () => {
  const m = await mount();
  m.click("notes");
  const walk = await shown();
  const frame = walk.querySelector<HTMLElement>(".walk-body");
  const body = frame?.querySelector<HTMLElement>(".pad-editor") ?? frame;

  if (!frame || !body) throw new Error("no step body");

  const metrics = (scrollHeight: number, scrollTop: number) => {
    Object.defineProperty(body, "scrollHeight", { configurable: true, value: scrollHeight });
    Object.defineProperty(body, "clientHeight", { configurable: true, value: 300 });
    Object.defineProperty(body, "scrollTop", { configurable: true, writable: true, value: scrollTop });
    fireEvent.scroll(body);
  };

  metrics(900, 0);
  await waitFor(() => expect(frame.hasAttribute("data-more")).toBe(true));
  metrics(900, 600);
  await waitFor(() => expect(frame.hasAttribute("data-more")).toBe(false));
  metrics(300, 0);
  expect(frame.hasAttribute("data-more")).toBe(false);
});

/** Opens the listed Pad `name` as the Pad list does, without pressing Edit. */
const openFromList = async (name: string) => {
  const row = await findPadRow(name);

  row.focus({ preventScroll: true });
  fireEvent.keyDown(row, { key: "Enter", code: "Enter" });
};

const textbox = () => screen.queryByLabelText("Pad body", { selector: '[role="textbox"]' });

it("pw11_opening_a_pad_shows_its_walk_and_no_editor", async () => {
  await openShelf([padOf("notes", AGENT, TEXT(3))]);
  await openFromList("notes");
  expect(await step()).toEqual([1, 3]);
  expect(textbox()?.getAttribute("contenteditable")).not.toBe("true");
  expect(document.querySelectorAll("[contenteditable=true]")).toHaveLength(0);
  cleanup();

  const m = await mount();
  m.open({ kind: "link", url: `roundup://pad/notes?project=${KEY}`, surface: "/project" });
  expect(await step()).toEqual([1, 3]);
  expect(document.querySelectorAll("[contenteditable=true]")).toHaveLength(0);
});

it("pw11_a_pad_link_with_a_heading_opens_the_step_that_holds_it", async () => {
  const m = await mount();
  m.open({ kind: "link", url: `roundup://pad/notes?project=${KEY}#Part%202`, surface: "/project" });
  expect(await step()).toEqual([2, 3]);
});

it("pw12_edit_shows_the_editor", async () => {
  await openShelf([padOf("notes", AGENT, TEXT(3))]);
  await openFromList("notes");
  await step();
  fireEvent.click(screen.getByRole("button", { name: "Edit" }));
  await waitFor(() => expect(textbox()?.getAttribute("contenteditable")).toBe("true"));
  expect(walkEl()).toBeNull();
});

it("pw12_done_saves_then_shows_the_walk_at_the_carets_step", async () => {
  const shelf = await openShelf([padOf("notes", AGENT, TEXT(3))]);
  const root = await openPad("notes");
  const writes = () => shelf.app.calls.filter(call => call.method === "pad.write");

  root.value = "# Part 1\nBody 1\n\n# Part 2\nedited\n\n# Part 3\nBody 3";

  // The caret goes to the end of the document, whose size in ProseMirror positions is found by trying down from the text's length.
  for (let at = root.value.length; at > 0; at--) {
    try { root.setSelectionRange(at, at, "none"); break; } catch { /* beyond the document */ }
  }

  fireEvent.click(screen.getByRole("button", { name: "Done" }));
  expect(await step()).toEqual([3, 3]);
  expect(writes()).toHaveLength(1);
  expect(shelf.state.pads[0]?.text).toContain("edited");
});

it("pw13_a_new_empty_pad_opens_in_edit", async () => {
  await openShelf([padOf("notes", AGENT, "")]);
  await openFromList("notes");
  await waitFor(() => expect(textbox()?.getAttribute("contenteditable")).toBe("true"));
  expect(walkEl()).toBeNull();
});

it("pw13_a_pad_with_a_kept_draft_opens_in_edit", async () => {
  const pad = padOf("notes", AGENT, TEXT(3));
  const shelf = await openShelf([pad]);

  shelf.connected.drafts.edit({ surface: "pads", object: pad.incarnation, recipient: null }, { originalName: "notes", source: "# Part 1\nkept", base: pad.text, baseRevision: pad.revision }, null, "ordinary");
  await openFromList("notes");
  await waitFor(() => expect(textbox()?.getAttribute("contenteditable")).toBe("true"));
  expect(walkEl()).toBeNull();
});

it("pk3_a_pick_in_a_walk_step_keeps_the_walk_open_and_sends_no_finish", async () => {
  const code = "````ts\nconst x = 1;\n````";
  const pick = `\`\`\`\`\`pick\nagent: chosen\n--- One\n${code}\n--- Two\n${code}\n\`\`\`\`\`\n`;
  const m = await mount({ pads: { choice: `# Part 1\n\n${pick}\n# Part 2\nBody 2` } });
  m.click("choice", "t-chosen");

  const walk = await shown();

  const second = await waitFor(() => {
    const found = walk.querySelectorAll<HTMLElement>(".pick-option")[1];

    if (!found) throw new Error("no pick block yet");

    return found;
  });

  fireEvent.click(second);
  fireEvent.click(second);

  await waitFor(() => expect(m.picks()).toHaveLength(1));
  expect(m.picks()[0]).toMatchObject({ body: "picked B “Two” in pick 1 of “choice”" });
  expect(m.messages()).toEqual([]);
  expect(document.querySelector(".ask-input")).toBeNull();
  expect(walkEl()).not.toBeNull();
  expect(await step()).toEqual([1, 2]);
});

it("ty3_a_toy_in_a_walk_step_keeps_the_walk_open_and_sends_no_finish", async () => {
  const toy = "`````toy\nagent: chosen\nmodel: retry\ntitle: tries\nattempts: 4 | 1..8\nwait: 100 | 50..2000\n`````\n";
  const m = await mount({ pads: { choice: `# Part 1\n\n${toy}\n# Part 2\nBody 2` } });
  m.click("choice", "t-chosen");

  const walk = await shown();

  const use = await waitFor(() => {
    const found = walk.querySelector<HTMLElement>(".toy-use");

    if (!found) throw new Error("no toy block yet");

    return found;
  });

  fireEvent.click(use);

  await waitFor(() => expect(m.messages()).toHaveLength(1));
  expect(m.messages()[0]?.body).toMatch(/^set tries: attempts 4, wait 100.* in “choice”$/);
  expect(document.querySelector(".ask-input")).toBeNull();
  expect(walkEl()).not.toBeNull();
  expect(await step()).toEqual([1, 2]);
});

it("pv6_a_scrolled_step_marks_more_above_and_clears_at_the_top", async () => {
  const m = await mount();
  m.click("notes");
  const walk = await shown();
  const frame = walk.querySelector<HTMLElement>(".walk-body");
  const body = frame?.querySelector<HTMLElement>(".pad-editor") ?? frame;

  if (!frame || !body) throw new Error("no step body");

  const scrolled = (scrollTop: number) => {
    Object.defineProperty(body, "scrollHeight", { configurable: true, value: 900 });
    Object.defineProperty(body, "clientHeight", { configurable: true, value: 300 });
    Object.defineProperty(body, "scrollTop", { configurable: true, writable: true, value: scrollTop });
    fireEvent.scroll(body);
  };

  scrolled(0);
  await waitFor(() => expect(frame.hasAttribute("data-above")).toBe(false));
  scrolled(200);
  await waitFor(() => expect(frame.hasAttribute("data-above")).toBe(true));
  scrolled(0);
  await waitFor(() => expect(frame.hasAttribute("data-above")).toBe(false));
});
