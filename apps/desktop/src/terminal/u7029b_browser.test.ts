import { beforeAll, expect, it } from "vitest";
import { read } from "../ui/tabsBrowser";
import { batch, load, placement, setViewport } from "./u514Browser";

beforeAll(setViewport);

// Claude Code's fullscreen modes, then SGR-Pixels (`DECSET 1016`), which it sets once herdr-core answers `CSI 16 t` with its own 10×20 cell.
const PIXEL_MOUSE =
  "\x1b[?1049h\x1b[?1000h\x1b[?1002h\x1b[?1003h\x1b[?1006h\x1b[?1016h\x1b[2J\x1b[H";

const SGR_PREFIX = "\x1b[<";

// The program's reading of a pixel report: Claude Code 2.1.323 divides by the cell herdr-core gave it and counts from 1.
const CORE_CELL = { width: 10, height: 20 };

const cellOf = (data: string) => {
  const fields = data.startsWith(SGR_PREFIX)
    ? /^(\d+);(\d+);(\d+)([Mm])$/.exec(data.slice(SGR_PREFIX.length))
    : null;

  if (!fields) return [];

  const [, button, x, y, final] = fields;

  // Plain motion (button 35) only hovers; presses, drags and releases pick and select.
  return button === "35"
    ? []
    : [
        [
          final,
          Math.floor(Number(x) / CORE_CELL.width) + 1,
          Math.floor(Number(y) / CORE_CELL.height) + 1,
        ],
      ];
};

it("u7029b_a_pixel_mouse_report_lands_on_the_cell_under_the_pointer", async () => {
  await load();

  const selector = await placement("agent", false, `${PIXEL_MOUSE}pick a row`);

  const screen = await read<{
    x: number;
    y: number;
    width: number;
    height: number;
  }>(`(() => {
    const box = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect();
    const size = window.__emu.fit();
    return { x: box.left, y: box.top, width: box.width / size.cols, height: box.height / size.rows };
  })()`);

  const at = (col: number, row: number) => [
    String(Math.round(screen.x + screen.width * (col - 0.5))),
    String(Math.round(screen.y + screen.height * (row - 0.5))),
  ];

  await batch(["eval", "window.__sent = window.__fake.app.calls.length"]);
  await batch(
    ["mouse", "move", ...at(40, 10)],
    ["mouse", "down"],
    ["mouse", "up"],
    ["mouse", "down"],
    ["mouse", "move", ...at(52, 13)],
    ["mouse", "up"],
    ["wait", "300"],
  );

  const sent = await read<string[]>(
    "window.__fake.app.calls.slice(window.__sent).filter(call => call.method === 'terminal.write').map(call => atob(call.params.data))",
  );

  expect(sent.flatMap(cellOf)).toEqual([
    ["M", 40, 10],
    ["m", 40, 10],
    ["M", 40, 10],
    ["M", 52, 13],
    ["m", 52, 13],
  ]);
}, 120_000);
