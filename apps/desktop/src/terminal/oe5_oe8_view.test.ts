import * as xtermModule from "@xterm/xterm";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { cellOf, frameOf, present, viewedTerminal } from "../testing/viewFrames";
import { createViewEmulators } from "./viewPainters";
import { createXtermEmulators, type Emulator } from "./emulator";
import FRAMES from "./fixtures/oe1-view-frames.json";

const encode = (text: string) => new TextEncoder().encode(text);

const open: Emulator[] = [];

beforeEach(() => {
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} }));
});

afterEach(() => {
  for (const emulator of open.splice(0)) emulator.dispose();
  document.body.replaceChildren();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const make = (viewing: boolean) => {
  const spy = vi.spyOn(xtermModule, "Terminal");
  const emulator = (viewing ? createViewEmulators : createXtermEmulators)(undefined, () => ({ activate() {}, dispose() {}, onContextLoss() { return { dispose() {} }; } }))("t");
  const terminal = present(spy.mock.instances[0]);
  const sent: string[] = [];

  spy.mockRestore();
  open.push(emulator);
  emulator.onInput((bytes) => { sent.push(new TextDecoder().decode(bytes)); });
  emulator.show(document.body.appendChild(document.createElement("div")));

  return { emulator, terminal, sent, write: (text: string) => new Promise<void>((done) => { emulator.write(encode(text), done); }) };
};

const view = async (given: Parameters<typeof viewedTerminal>[1]) => {
  const viewed = viewedTerminal("t", given);
  const shown = make(true);
  const asked: { line: number | null; answer: () => Promise<void> }[] = [];
  const reads = vi.fn(viewed.text);
  const turns = vi.fn(viewed.turns);

  present(shown.emulator.view).connect({
    scroll: (line) => new Promise((resolve) => {
      asked.push({ line, answer: async () => {
        viewed.scroll(line);
        resolve();
        await shown.write(viewed.frame());
      } });
    }),
    text: async (from, to) => reads({ from, to }),
    turns: async () => turns(),
  });
  await shown.write(viewed.frame());

  return { ...shown, viewed, asked, reads, turns, paint: () => shown.write(viewed.frame()), rows: () => Array.from({ length: shown.terminal.rows }, (_, row) => shown.terminal.buffer.active.getLine(row)?.translateToString(true)) };
};

const lines = (count: number) => Array.from({ length: count }, (_, line) => `line ${line}`);

it("oe5_one_scroll_request_is_in_flight_and_later_ones_merge", async () => {
  const { emulator, asked, rows } = await view({ cols: 20, rows: 4, lines: lines(100) });

  for (const line of [80, 60, 40, 20]) emulator.restoreScroll?.({ line, anchor: "" });

  expect(asked.map(({ line }) => line)).toEqual([80]);
  await present(asked[0]).answer();
  await vi.waitFor(() => expect(asked.map(({ line }) => line)).toEqual([80, 20]));
  await present(asked[1]).answer();
  expect(rows()).toEqual(["line 20", "line 21", "line 22", "line 23"]);
  expect(emulator.isAtBottom()).toBe(false);
});

it("oe5_the_alternate_screen_takes_no_scroll_request", async () => {
  const { emulator, viewed, asked, paint } = await view({ cols: 20, rows: 4, lines: lines(100) });

  viewed.alternate(true);
  await paint();
  emulator.restoreScroll?.({ line: 10, anchor: "" });
  expect(asked).toEqual([]);
});

it("oe6_a_selection_keeps_its_text_when_output_scrolls_it_off_the_screen", async () => {
  const { emulator, terminal, viewed, paint, reads } = await view({ cols: 20, rows: 4, lines: [...lines(20), "a long line that wraps over rows"] });
  const kept = "a long line that wraps over rows\nafter 0";

  viewed.print("after 0");
  await paint();
  terminal.selectLines(20, 22);
  expect(await emulator.copyText?.()).toBe(kept);
  expect(reads).not.toHaveBeenCalled();

  for (const line of lines(30)) viewed.print(line);

  await paint();
  expect(await emulator.copyText?.()).toBe(kept);
});

const turnOf = (first: number, last: number | null, command: string, exit: number | null = 0) => ({ first, last, exit, cwd: "/work", command });

it("oe5_the_rows_above_are_read_only_when_the_top_row_continues_them", async () => {
  const { emulator, asked, reads, viewed, paint } = await view({ cols: 20, rows: 4, lines: ["a long line that wraps over rows", ...lines(20)] });

  const labels = () => [...document.querySelectorAll(".turn-gutter")].map((strip) => strip.getAttribute("aria-label"));

  viewed.mark([turnOf(1, 4, "one"), turnOf(5, 9, "two")]);
  await paint();
  emulator.restoreScroll?.({ line: 5, anchor: "" });
  await present(asked[0]).answer();
  await vi.waitFor(() => expect(labels()).toEqual(["Select command: line 3"]));
  expect(reads).not.toHaveBeenCalled();
  emulator.restoreScroll?.({ line: 1, anchor: "" });
  await present(asked[1]).answer();
  await vi.waitFor(() => expect(reads.mock.calls).toEqual([[{ from: { line: 0, col: 0 }, to: { line: 1, col: 19 } }]]));
});

it("u514_a_view_reads_the_turns_once_per_change_and_selects_a_whole_one", async () => {
  const { emulator, viewed, paint, turns, rows } = await view({ cols: 20, rows: 4, lines: ["$ one", "1", "$ two", ...lines(20)] });
  const strips = () => [...document.querySelectorAll(".turn-gutter")].map((strip) => strip.getAttribute("aria-label"));

  viewed.print("more");
  await paint();
  expect([turns.mock.calls.length, emulator.turns()]).toEqual([0, []]);

  viewed.mark([turnOf(0, 1, "one"), turnOf(2, 23, "two", null)]);
  await paint();
  await paint();
  await vi.waitFor(() => expect(strips()).toEqual(["Select command: two"]));
  expect(turns).toHaveBeenCalledOnce();
  expect(rows()).not.toContain("$ two");
  emulator.selectTurn(0, false);
  expect(await emulator.copyText?.()).toBe("$ one\n1");
  emulator.selectTurn(1, true);
  expect(await emulator.copyText?.()).toBe(["$ one", "1", "$ two", ...lines(20), "more"].join("\n"));
  viewed.alternate(true);
  await paint();
  expect(emulator.turns()).toEqual([]);
});

it("u514_a_running_turn_in_a_view_ends_at_the_cursor_and_a_dropped_one_is_gone", async () => {
  const { emulator, viewed, paint } = await view({ cols: 20, rows: 4, lines: lines(10), dropped: 5 });

  viewed.mark([turnOf(4, 6, "gone"), turnOf(13, null, "sleep 9", null)]);
  await paint();
  await vi.waitFor(() => expect(emulator.turns()).toEqual([turnOf(13, 13, "sleep 9", null)]));
});

it("oe6_select_all_copies_every_kept_line", async () => {
  const { emulator, terminal } = await view({ cols: 20, rows: 4, lines: lines(500), dropped: 30 });

  terminal.selectAll();
  expect(await emulator.copyText?.()).toBe(lines(500).join("\n"));
});

const KEYS: KeyboardEventInit[] = [
  { key: "a", code: "KeyA", keyCode: 65 },
  { key: "ArrowUp", code: "ArrowUp", keyCode: 38 },
  { key: "ArrowLeft", code: "ArrowLeft", keyCode: 37, altKey: true },
  { key: "Backspace", code: "Backspace", keyCode: 8, altKey: true },
  { key: "Enter", code: "Enter", keyCode: 13, shiftKey: true },
  { key: "c", code: "KeyC", keyCode: 67, ctrlKey: true },
  { key: "Home", code: "Home", keyCode: 36 },
  { key: "F5", code: "F5", keyCode: 116, shiftKey: true },
];

it.each(["", "\x1b[?1h", "\x1b[?2004h", "\x1b[>1u", "\x1b[=11;1u"])("oe8_keys_composed_text_and_pastes_send_the_same_bytes_as_today_under_%j", async (modes) => {
  const today = make(false);
  const viewing = await view({ cols: 20, rows: 4, lines: ["prompt"] });

  await today.write(`prompt${modes}`);
  viewing.viewed.modes(modes);
  await viewing.paint();

  const typed = async ({ emulator, terminal, sent }: ReturnType<typeof make>) => {
    const field = present(terminal.textarea);

    for (const key of KEYS) for (const type of ["keydown", "keypress", "keyup"]) {
      if (type === "keypress" && key.key !== "a") continue;
      field.dispatchEvent(new KeyboardEvent(type, { ...key, charCode: type === "keypress" ? 97 : 0, bubbles: true, cancelable: true }));
    }

    field.dispatchEvent(new CompositionEvent("compositionstart"));
    field.value += "日本é";
    field.dispatchEvent(new CompositionEvent("compositionupdate", { data: "日本é" }));
    field.dispatchEvent(new CompositionEvent("compositionend", { data: "日本é" }));
    await new Promise((done) => setTimeout(done, 5));
    emulator.paste("two\nlines");
    await vi.waitFor(() => expect(sent.join("")).toContain("two"));

    return sent.join("");
  };

  const expected = await typed(today);

  expect(expected).toContain("日本é");
  expect(await typed(viewing)).toBe(expected);
});

const cells = (terminal: xtermModule.Terminal) => {
  // SAFETY: pinned xterm 6.1 keeps link targets on `_core._oscLinkService`; its public API does not read them.
  const links = (terminal as xtermModule.Terminal & { _core: { _oscLinkService: { getLinkData(id: number): { uri: string } | undefined } } })._core._oscLinkService;
  const buffer = terminal.buffer.active;

  const rows = Array.from({ length: terminal.rows }, (_, row) => {
    const line = present(buffer.getLine(buffer.baseY + row));

    return {
      wrapped: row > 0 && line.isWrapped,
      cells: Array.from({ length: terminal.cols }, (_, col) => {
        // SAFETY: pinned xterm 6.1 loads a `CellData`, which keeps `extended`; its public cell does not read the underline or link.
        const cell = present(line.getCell(col)) as xtermModule.IBufferCell & { extended: { urlId: number; underlineStyle: number; underlineColor: number } };
        const colour = [cell.getFgColorMode(), cell.getFgColor(), cell.getBgColorMode(), cell.getBgColor()].join(",");
        const style = [cell.isBold(), cell.isItalic(), cell.isDim(), cell.isInverse(), cell.isInvisible(), cell.isStrikethrough(), cell.isUnderline() ? cell.extended.underlineStyle : 0, cell.isUnderline() ? cell.extended.underlineColor : 0].map(Number).join(",");

        return [cell.getChars() || " ", cell.getWidth(), colour, style, links.getLinkData(cell.extended.urlId)?.uri ?? ""].join("|");
      }),
    };
  });

  return { rows, cursor: [buffer.cursorX, buffer.cursorY], modes: terminal.modes };
};

const bytes = (base64: string) => Uint8Array.from(atob(base64), (char) => char.charCodeAt(0));

it.each(Object.entries(FRAMES))("oe1_the_daemons_frames_paint_the_screen_the_program_made_%s", async (_name, { cols, rows, program, frames }) => {
  const today = make(false);
  const viewing = make(true);

  today.terminal.resize(cols, rows);
  await new Promise<void>((done) => { today.emulator.write(bytes(program), done); });

  for (const frame of frames) await new Promise<void>((done) => { viewing.emulator.write(bytes(frame), done); });

  expect(cells(viewing.terminal)).toEqual(cells(today.terminal));
  expect(viewing.sent).toEqual([]);
});

const painted = (terminal: xtermModule.Terminal) => {
  const buffer = terminal.buffer.active;

  return Array.from({ length: buffer.length }, (_, row) => {
    const line = present(buffer.getLine(row));

    return Array.from({ length: line.length }, (_, col) => present(line.getCell(col))).filter((cell) => cell.getWidth() > 0).map((cell) => ({ text: cell.getChars(), width: cell.getWidth(), bold: cell.isBold() > 0 }));
  });
};

const randomFrom = (seed: number) => () => {
  seed = Math.imul(seed ^ seed >>> 15, seed | 1) + 0x6d2b79f5 | 0;

  return (seed >>> 0) / 2 ** 32;
};

const SURE = [{ text: "a", width: 1 }, { text: "é", width: 1 }, { text: "日", width: 2 }].map((cell) => ({ ...cell, bold: false }));

const STATED = [
  { text: "\u{1fae0}", width: 1 },
  { text: "\u{1fae0}", width: 2 },
  { text: "\u{1f468}\u200d\u{1f469}\u200d\u{1f467}", width: 2 },
  { text: "\u{1f1e9}\u{1f1ea}", width: 2 },
  { text: "\u261d\ufe0f", width: 1 },
  { text: ";\u0301", width: 1 },
  { text: "\u0301", width: 1 },
  { text: "\u00ad", width: 1 },
  { text: "\u200b", width: 1 },
  { text: "\x7f", width: 1 },
].map((cell) => ({ ...cell, bold: true }));

it.each([1, 2, 3, 4, 5, 6])("oe1_after_any_resizes_the_painter_holds_the_rows_and_widths_of_the_frame_%i", async (seed) => {
  const { terminal, write } = make(true);
  const random = randomFrom(seed);
  const below = (count: number) => Math.floor(random() * count);

  const rowOf = (room: number): typeof SURE => {
    const fitting = [...SURE, ...STATED].filter(({ width }) => width <= room);
    const next = fitting[below(fitting.length)];

    return next ? [next, ...rowOf(room - next.width)] : [];
  };

  for (let step = 0; step < 60; step += 1) {
    const cols = 2 + below(12);
    const rows = Array.from({ length: 1 + below(8) }, () => rowOf(cols));
    const wraps = rows.map((_, row) => row < rows.length - 1 && random() < 0.4);

    await write(frameOf({ cols, first: 0, top: 0, end: rows.length, cursor: { row: below(rows.length), col: below(cols) }, rows: rows.map((row, at) => ({ text: row.map((cell) => cell.bold ? `\x1b[1m${cellOf(cell)}\x1b[m` : cell.text).join(""), wraps: wraps[at] === true })) }));

    expect({ rows: painted(terminal), base: terminal.buffer.active.baseY, wrapped: rows.map((_, row) => terminal.buffer.active.getLine(row)?.isWrapped) }).toEqual({ rows, base: 0, wrapped: [false, ...wraps.slice(0, -1)] });
  }
});

it("oe6_a_selection_survives_a_change_of_height_and_not_of_width", async () => {
  const { terminal, write } = make(true);
  const paint = (cols: number, count: number) => write(frameOf({ cols, first: 0, top: 0, end: count, rows: lines(count).map((text) => ({ text, wraps: false })) }));

  await paint(10, 6);
  terminal.select(0, 1, 6);
  await paint(10, 3);
  await paint(10, 8);
  expect(terminal.getSelection()).toBe("line 1");
  await paint(9, 8);
  expect(terminal.hasSelection()).toBe(false);
});
