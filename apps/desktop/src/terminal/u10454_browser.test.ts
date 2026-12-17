import { beforeAll, expect, it } from "vitest";
import { browser, read } from "../ui/tabsBrowser";
import { placement, setViewport } from "./u514Browser";

beforeAll(setViewport);

const ROWS = Array.from({ length: 10 }, (_, row) => Array.from({ length: 16 }, (_, col) => String.fromCodePoint(0x2500 + row * 16 + col)).join(""));

const OUTPUT = `\x1b[2J\x1b[H${ROWS.join("\r\n")}`;

/** The cells holding no ink: every pixel of the cell equals its first pixel. */
const blanks = (selector: string) => read<string[]>(`new Promise(resolve => { window.__emu.redraw(); requestAnimationFrame(() => {
  const screen = document.querySelector(${JSON.stringify(selector)});
  const { cols, rows } = window.__emu.serialize();
  const box = screen.getBoundingClientRect();
  const cw = box.width / cols, ch = box.height / rows;
  const canvas = screen.querySelector('canvas:not(.xterm-link-layer)');
  const copy = document.createElement('canvas');
  copy.width = canvas.width; copy.height = canvas.height;
  const context = copy.getContext('2d');
  context.drawImage(canvas, 0, 0);
  const scale = canvas.width / box.width;
  const missing = [];
  for (let row = 0; row < ${ROWS.length}; row++) for (let col = 0; col < 16; col++) {
    const data = context.getImageData(Math.floor(col * cw * scale), Math.floor(row * ch * scale), Math.floor(cw * scale), Math.floor(ch * scale)).data;
    let ink = false;
    for (let i = 4; i < data.length && !ink; i += 4) ink = data[i] !== data[0] || data[i + 1] !== data[1] || data[i + 2] !== data[2];
    if (!ink) missing.push(row + ',' + col);
  }
  resolve(missing);
})})`);

const sample = (selector: string) => read<string>(`new Promise(resolve => { window.__emu.redraw(); requestAnimationFrame(() => {
  const canvas = document.querySelector(${JSON.stringify(selector)}).querySelector('canvas:not(.xterm-link-layer)');
  const copy = document.createElement('canvas');
  copy.width = canvas.width; copy.height = canvas.height;
  copy.getContext('2d').drawImage(canvas, 0, 0);
  resolve(copy.toDataURL());
})})`);

it("u10454a_box_drawing_written_before_the_font_is_ready_draws_every_cell", async () => {
  const selector = await placement("agent", false, OUTPUT, false, "webgl");

  await browser("set", "media", "dark");
  await browser("eval", "document.fonts.ready.then(() => { window.__fontsReady = true; })");
  await browser("wait", "--fn", "window.__fontsReady === true");

  // U10454a commissions this painted-cell assertion.
  // oxlint-disable-next-line anti-slop/no-new-web-assertions
  expect(await blanks(selector)).toEqual([]);
}, 90_000);

it("u10454b_a_resize_paints_the_same_box_drawing_pixels", async () => {
  const selector = await placement("agent", false, OUTPUT, false, "webgl");
  const before = await sample(selector);

  await browser("set", "viewport", "1400", "900");
  await browser("set", "viewport", "1512", "950");

  // oxlint-disable-next-line anti-slop/no-new-web-assertions
  expect(await blanks(selector)).toEqual([]);
  // oxlint-disable-next-line anti-slop/no-new-web-assertions
  expect(await sample(selector)).toBe(before);
}, 90_000);
