import { expect, it, vi } from "vitest";
import { Terminal } from "@xterm/xterm";
import { trackHyperlinks } from "./hyperlinks";
import type { Core } from "./hyperlinks";
import { createLinkProvider } from "./linkProvider";
import { playLines } from "./playLines";

const ROWS = 6;

const COLS = 10;

const ALTERNATE = "\x1b[?1049h\x1b[H";

/** Far above what one lookup needs, so a walk that never ends fails here instead of hanging the run. */
const READS = 1000;

/** A Terminal showing `text`, whose row reads throw past `READS`. */
const counted = async (text: string, scrollback = 1000) => {
  const terminal = new Terminal({ cols: COLS, rows: ROWS, scrollback, allowProposedApi: true });

  await new Promise<void>((done) => terminal.write(text, done));

  // SAFETY: pinned xterm 6.1 keeps its rows on `_core`; both `getLine` and the OSC 8 lookup read them there.
  const core = (terminal as Terminal & { _core: Core })._core;
  const lines = core._bufferService.buffer.lines;
  const read = lines.get.bind(lines);
  let reads = 0;

  vi.spyOn(lines, "get").mockImplementation((row) => {
    if (++reads > READS) throw new Error(`more than ${READS} row reads`);

    return read(row);
  });

  return { terminal, core };
};

const lookUp = (terminal: Terminal, y: number) => createLinkProvider(terminal, () => {}).provideLinks(y, () => {});

const wrapped = "x".repeat(COLS * (ROWS + 2));

const boxed = Array.from({ length: ROWS }, () => "│ hi │").join("\r\n");

it.each([
  ["one wrapped line fills the alternate screen", ALTERNATE + wrapped, 1000],
  ["a box fills the alternate screen", ALTERNATE + boxed, 1000],
  ["one wrapped line fills the scrollback", "x".repeat(COLS * 400), 200],
  ["a box fills the scrollback", Array.from({ length: 400 }, () => "│ hi │").join("\r\n"), 200],
])("u365i_a_lookup_ends_when_%s", async (_name, text, scrollback) => {
  const { terminal } = await counted(text, scrollback);

  for (const y of [1, terminal.buffer.active.length]) {
    expect(() => lookUp(terminal, y)).not.toThrow();
  }
});

it("u365i_an_osc8_link_on_every_row_ends", async () => {
  const { terminal, core } = await counted(`${ALTERNATE}\x1b]8;;https://a.io/x\x1b\\${wrapped}\x1b]8;;\x1b\\`);
  // SAFETY: the same pinned `_core` as above.
  const link = trackHyperlinks(Object.assign(terminal, { _core: core }), () => {}).at({ x: 2, row: 2 });

  expect(link?.range).toEqual({ start: { x: 1, y: 1 }, end: { x: COLS, y: ROWS } });
});

it("u365i_printed_commands_end_on_a_full_screen", async () => {
  const { terminal } = await counted(ALTERNATE + wrapped);

  expect(playLines(terminal, ["ls"])).toEqual([]);
});
