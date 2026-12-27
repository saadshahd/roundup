import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import * as xtermModule from "@xterm/xterm";
import { createRoot } from "solid-js";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { info, node } from "../testing/nodes";
import { present, viewedTerminal } from "../testing/viewFrames";
import { createViewEmulators } from "./viewPainters";
import { callsTo, connectFakeProject } from "./paneHarness";
import { createScreens, type Screens } from "./screens";

let screens: Screens | undefined;

beforeEach(() => {
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} }));
});

afterEach(() => {
  screens?.dispose();
  document.body.replaceChildren();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const history = (name: string, count: number) => Array.from({ length: count }, (_, line) => `${name} line ${line}`);

const open = async (ids: string[]) => {
  const spy = vi.spyOn(xtermModule, "Terminal");
  const { app, connected } = await connectFakeProject(ids.map((id) => node(id)), ids.map((id) => info(`t-${id}`)));
  const factory = createViewEmulators(undefined, () => ({ activate() {}, dispose() {}, onContextLoss() { return { dispose() {} }; } }));

  screens = createRoot(() => createScreens(connected, factory));

  const host = document.body.appendChild(document.createElement("div"));

  return { app, screens, host, painters: () => spy.mock.instances, painter: () => present(spy.mock.instances[0]), show: (id: string) => screens?.show(`t-${id}`, host) };
};

const rowsOf = (terminal: Terminal) => Array.from({ length: terminal.buffer.active.length }, (_, row) => terminal.buffer.active.getLine(row)?.translateToString(true));

it("oe4_showing_takes_one_view_and_one_frame_of_the_screen_alone", async () => {
  const { app, painter, show, screens } = await open(["a"]);

  viewedTerminal("t-a", { cols: 40, rows: 5, lines: history("a", 10_000) }).serve(app);
  show("a");
  await vi.waitFor(() => expect(rowsOf(painter())).toEqual(history("a", 10_000).slice(-5)));
  expect(app.outputSubscriptions.map(({ id, view }) => ({ id, view }))).toEqual([{ id: "t-a", view: true }]);

  for (const method of ["terminal.snapshot", "terminal.catchUp", "terminal.read"]) expect(callsTo(app, method)).toEqual([]);

  screens.emulatorFor("t-a").restoreScroll?.({ line: 5, anchor: "" });
  await vi.waitFor(() => expect(rowsOf(painter())).toEqual(history("a", 10_000).slice(5, 10)));
  expect(screens.isAtBottom("t-a")).toBe(false);
  painter().input("ls\r", true);
  await vi.waitFor(() => expect(rowsOf(painter())).toEqual(history("a", 10_000).slice(-5)));
  expect(present(app.outputSubscriptions[0]).scrolled).toEqual([5, null]);
  await vi.waitFor(() => expect(callsTo(app, "terminal.write")).toEqual([{ id: "t-a", data: btoa("ls\r") }]));
});

it("oe4_showing_a_terminal_that_was_scrolled_up_starts_at_that_place", async () => {
  const { app, painter, show, screens } = await open(["a"]);

  viewedTerminal("t-a", { cols: 40, rows: 5, lines: history("a", 50) }).serve(app);
  show("a");
  await vi.waitFor(() => expect(rowsOf(painter())).toContain("a line 49"));
  screens.emulatorFor("t-a").restoreScroll?.({ line: 5, anchor: "" });
  await vi.waitFor(() => expect(rowsOf(painter())).toContain("a line 5"));
  screens.hide("t-a");
  show("a");
  await vi.waitFor(() => expect(rowsOf(painter())).toEqual(history("a", 50).slice(5, 10)));
  await vi.waitFor(() => expect(present(app.outputSubscriptions[1]).consumed).toHaveLength(1));
  expect(app.outputSubscriptions.map(({ line, scrolled }) => ({ line, scrolled }))).toEqual([{ line: null, scrolled: [5] }, { line: 5, scrolled: [] }]);
  expect(screens.isAtBottom("t-a")).toBe(false);
});

it("oe8_a_programs_copy_inside_a_frame_is_copied_once", async () => {
  const { app, painter, show } = await open(["a"]);
  const viewed = viewedTerminal("t-a", { cols: 40, rows: 5, lines: history("a", 50) });
  const paint = viewed.serve(app);

  show("a");
  await vi.waitFor(() => expect(rowsOf(painter())).toContain("a line 49"));
  viewed.modes(`\x1b]52;c;${btoa("copied")}\x07`);
  paint();
  viewed.modes("");
  viewed.print("after");
  paint();
  await vi.waitFor(() => expect(rowsOf(painter())).toContain("after"));
  expect(app.clipboardWrites).toEqual(["copied"]);
});

it("oe3_hiding_ends_the_view_and_keeps_no_rows", async () => {
  const { app, painter, show, screens } = await open(["a"]);

  viewedTerminal("t-a", { cols: 40, rows: 5, lines: history("a", 50) }).serve(app);
  show("a");
  await vi.waitFor(() => expect(rowsOf(painter())).toContain("a line 49"));
  screens.hide("t-a");
  expect(present(app.outputSubscriptions[0]).released).toBe(true);
  expect(rowsOf(painter()).join("")).toBe("");
});

it("oe3_one_painter_serves_the_next_terminal_and_paints_nothing_of_the_last", async () => {
  const { app, painter, painters, show, screens } = await open(["a", "b"]);
  const last = viewedTerminal("t-a", { cols: 40, rows: 5, lines: history("a", 50) }).serve(app);

  viewedTerminal("t-b", { cols: 30, rows: 4, lines: history("b", 20) }).serve(app);
  show("a");
  await vi.waitFor(() => expect(rowsOf(painter())).toContain("a line 49"));
  last();
  screens.hide("t-a");
  show("b");
  await vi.waitFor(() => expect(rowsOf(painter())).toEqual(history("b", 20).slice(-4)));
  expect(painters()).toHaveLength(1);
});

it("oe3_the_next_terminal_has_no_selection_mode_key_or_late_frame_of_the_last", async () => {
  const { app, painter, show, screens } = await open(["a", "b"]);
  const last = viewedTerminal("t-a", { cols: 40, rows: 5, lines: history("a", 5) });

  last.modes("\x1b[?1h\x1b[?2004h\x1b[?1000h");

  const printed = last.serve(app);

  viewedTerminal("t-b", { cols: 40, rows: 5, lines: history("b", 5) }).serve(app);
  show("a");
  await vi.waitFor(() => expect(painter().modes).toMatchObject({ applicationCursorKeysMode: true, bracketedPasteMode: true, mouseTrackingMode: "vt200" }));
  painter().selectAll();
  expect(screens.emulatorFor("t-a").selection()).toContain("a line 0");
  painter().input("a", true);
  screens.hide("t-a");
  show("b");
  painter().input("b", true);
  printed();
  await vi.waitFor(() => expect(rowsOf(painter())).toEqual(history("b", 5)));

  expect(painter().modes).toMatchObject({ applicationCursorKeysMode: false, bracketedPasteMode: false, mouseTrackingMode: "none" });
  expect(screens.emulatorFor("t-b").selection()).toBe("");
  await vi.waitFor(() => expect(callsTo(app, "terminal.write")).toEqual([{ id: "t-a", data: btoa("a") }, { id: "t-b", data: btoa("b") }]));
});

it("oe4_a_frame_is_on_the_painter_in_the_turn_it_arrives", async () => {
  const { app, painter, show } = await open(["a"]);
  const viewed = viewedTerminal("t-a", { cols: 40, rows: 5, lines: history("a", 5) });
  const printed = viewed.serve(app);

  show("a");
  await vi.waitFor(() => expect(rowsOf(painter())).toEqual(history("a", 5)));
  viewed.print("a line 5");
  printed();
  expect(rowsOf(painter())).toEqual(history("a", 6).slice(-5));
});

it("oe4_a_pane_is_measured_once_for_all_the_terminals_it_shows", async () => {
  const measured = vi.spyOn(FitAddon.prototype, "proposeDimensions").mockReturnValue({ cols: 40, rows: 5 });
  const { app, painter, screens, show } = await open(["a", "b"]);

  for (const id of ["a", "b"]) viewedTerminal(`t-${id}`, { cols: 40, rows: 5, lines: history(id, 5) }).serve(app);

  show("a");
  await vi.waitFor(() => expect(rowsOf(painter())).toEqual(history("a", 5)));
  measured.mockClear();
  screens.hide("t-a");
  expect(show("b")).toEqual({ cols: 40, rows: 5 });
  expect(measured).not.toHaveBeenCalled();

  measured.mockReturnValue({ cols: 20, rows: 3 });
  await vi.waitFor(() => expect(callsTo(app, "terminal.resize")).toEqual([{ id: "t-b", cols: 20, rows: 3 }]));
  screens.hide("t-b");
  expect(screens.show("t-a", document.body.appendChild(document.createElement("div")))).toEqual({ cols: 20, rows: 3 });
});

it("oe4_a_pane_and_a_bubble_are_not_measured_again_when_the_user_goes_back", async () => {
  const measured = vi.spyOn(FitAddon.prototype, "proposeDimensions").mockReturnValue({ cols: 40, rows: 5 });
  const { app, painter, screens, show } = await open(["a", "b"]);
  const bubble = document.body.appendChild(document.createElement("div"));

  for (const id of ["a", "b"]) viewedTerminal(`t-${id}`, { cols: 40, rows: 5, lines: history(id, 5) }).serve(app);

  show("a");
  await vi.waitFor(() => expect(rowsOf(painter())).toEqual(history("a", 5)));
  screens.hide("t-a");
  measured.mockReturnValue({ cols: 20, rows: 3 });
  screens.show("t-b", bubble);
  screens.hide("t-b");
  measured.mockClear();

  expect(show("a")).toEqual({ cols: 40, rows: 5 });
  screens.hide("t-a");
  expect(screens.show("t-b", bubble)).toEqual({ cols: 20, rows: 3 });
  expect(measured).not.toHaveBeenCalled();
});

it("oe4_the_terminal_the_user_leaves_is_not_drawn_again", async () => {
  const { app, painter, screens, show } = await open(["a", "b"]);
  const drawn = vi.fn();

  for (const id of ["a", "b"]) viewedTerminal(`t-${id}`, { cols: 40, rows: 5, lines: history(id, 5) }).serve(app);

  show("a");
  await vi.waitFor(() => expect(rowsOf(painter())).toEqual(history("a", 5)));
  painter().onRender(drawn);
  screens.hide("t-a");
  expect(drawn).not.toHaveBeenCalled();
  show("b");
  expect(drawn).toHaveBeenCalledOnce();
});

it("oe4_a_door_and_two_bubbles_shown_again_and_again_make_no_new_painter", async () => {
  const { app, screens, host, painters } = await open(["a", "b", "c", "d"]);
  const bubbles = ["c", "d"].map((id) => ({ id: `t-${id}`, host: document.body.appendChild(document.createElement("div")) }));

  for (const id of ["a", "b", "c", "d"]) viewedTerminal(`t-${id}`, { cols: 40, rows: 5, lines: [id] }).serve(app);

  const workstream = () => {
    screens.hide("t-b");
    screens.show("t-a", host);

    for (const bubble of bubbles) screens.show(bubble.id, bubble.host);
  };

  const agent = () => {
    for (const bubble of bubbles) screens.hide(bubble.id);

    screens.hide("t-a");
    screens.show("t-b", host);
  };

  workstream();
  agent();
  workstream();
  agent();
  workstream();
  expect(painters()).toHaveLength(3);
  await vi.waitFor(() => expect(painters().map((painter) => rowsOf(present(painter))[0]).sort()).toEqual(["a", "c", "d"]));
});

it("oe3_painters_no_terminal_takes_are_freed", async () => {
  const { screens, host, painters } = await open(["a", "b"]);
  const other = document.body.appendChild(document.createElement("div"));

  screens.show("t-a", host);
  screens.show("t-b", other);

  const freed = painters().map((painter) => vi.spyOn(present(painter), "dispose"));

  screens.hide("t-a");
  screens.hide("t-b");
  await vi.waitFor(() => { for (const dispose of freed) expect(dispose).toHaveBeenCalledOnce(); }, 4000);
});
