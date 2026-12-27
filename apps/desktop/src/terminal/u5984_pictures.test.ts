import * as xtermModule from "@xterm/xterm";
import type { IDecorationOptions, Terminal } from "@xterm/xterm";
import * as v from "valibot";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { pictureUrl } from "../app/tauri";
import { createXtermEmulators } from "./emulator";

const [cutFixture = ""] = Object.values(import.meta.glob<string>("./fixtures/claude-code-kitty-u1.cut.hex", { query: "?raw", import: "default", eager: true }));

Object.assign(window, { __TAURI_INTERNALS__: { convertFileSrc: (path: string) => `asset://localhost${path}` } });

const revoked: string[] = [];

beforeEach(() => {
  revoked.length = 0;
  vi.stubGlobal("fetch", vi.fn(async (url: string) => ({ ok: true, blob: async () => ({ url }) })));
  // SAFETY: the stubbed `fetch` above makes every blob a `{ url }` object, which is all this stub reads.
  URL.createObjectURL = ((blob: { url: string }) => `blob:${blob.url}`) as never;
  URL.revokeObjectURL = (url: string) => { revoked.push(url); };
});

const emulators: { dispose(): void }[] = [];

afterEach(() => {
  for (const emulator of emulators.splice(0)) emulator.dispose();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  localStorage.clear();
});

const settle = () => new Promise<void>(resolve => setTimeout(resolve, 0));

const bytes = (hex: string) => Uint8Array.from(hex.replaceAll(/\s/g, "").match(/../g) ?? [], pair => Number.parseInt(pair, 16));

const text = (value: string) => new TextEncoder().encode(value);

const frame = () => new Promise<void>(resolve => requestAnimationFrame(() => resolve()));

const PATH = "/data/pictures/1/3a1d5e8afcad516c567606a3b7beea9930aa5ef8c64d9b56390ccc852755322e.png";

type Drawn = { options: IDecorationOptions; line: number; paint: (element: HTMLElement) => void; dispose: ReturnType<typeof vi.fn>; element?: HTMLElement };

const open = (viewing = false) => {
  const created = vi.spyOn(xtermModule, "Terminal");
  const emulator = createXtermEmulators(undefined, () => ({ activate() {}, dispose() {}, onContextLoss() { return { dispose() {} }; } }), viewing)("t-a");
  // SAFETY: the spy on the `Terminal` constructor records the xterm `Terminal` the emulator just built.
  const terminal = created.mock.instances[0] as Terminal | undefined;

  if (!terminal) throw new Error("xterm was not created");
  created.mockRestore();
  emulators.push(emulator);
  terminal.resize(100, 60);

  const drawn: Drawn[] = [];

  vi.spyOn(terminal, "registerDecoration").mockImplementation((options) => {
    const entry: Drawn = { options, line: options.marker.line, paint: () => {}, dispose: vi.fn() };

    drawn.push(entry);

    // SAFETY: the page reads only `marker`, `dispose`, `element` and `onRender` from a decoration.
    return { marker: options.marker, dispose: entry.dispose, get element() { return entry.element; }, onRender: (paint: (element: HTMLElement) => void) => {
      entry.paint = (element) => { entry.element = element; paint(element); };

      return { dispose() {} };
    } } as never;
  });

  const write = async (data: Uint8Array) => {
    await new Promise<void>(resolve => emulator.write(data, resolve));
    await frame();
  };

  const alive = () => drawn.filter(entry => entry.dispose.mock.calls.length === 0);
  const live = () => alive().filter(entry => (entry.options.width ?? 0) > 2);
  const covers = () => alive().filter(entry => (entry.options.width ?? 0) <= 2);

  return { emulator, terminal, drawn, live, covers, write };
};

it("u5984b_a_picture_covers_its_placeholder_cells", async () => {
  const { terminal, live, covers, write } = open();
  const before = () => Array.from({ length: 60 }, (_, row) => terminal.buffer.active.getLine(row)?.translateToString(true));

  await write(bytes(cutFixture));

  expect(live().map(entry => [entry.line, entry.options.x, entry.options.width, entry.options.height])).toEqual([9, 10, 11, 12, 13].map(line => [line, 2, 60, 1]));
  expect(covers().map(entry => [entry.line, entry.options.x])).toEqual([9, 10, 11, 12, 13].map(line => [line, 62]));

  const element = document.createElement("div");

  live()[2]?.paint(element);
  await settle();

  const image = element.querySelector("img");

  expect(image?.src).toBe(`blob:asset://localhost${PATH}`);
  expect(image?.style.top).toBe("-200%");
  expect(image?.style.height).toBe("500%");
  expect(image?.style.width).toBe("100%");

  const screen = before();

  image?.dispatchEvent(new Event("error"));
  expect(element.querySelector("img")).toBeNull();
  expect(before()).toEqual(screen);
});

it("u5984b_a_picture_in_a_fullscreen_program_is_shown", async () => {
  const { live, write } = open();

  await write(text("\x1b[?1049h"));
  await write(bytes(cutFixture));

  const element = document.createElement("div");

  element.style.display = "none";
  expect(live().length).toBeGreaterThan(0);
  live()[0]?.paint(element);
  expect(element.style.display).toBe("block");
});

it("u5984b_program_text_after_a_picture_stays_uncovered", async () => {
  const { covers, write } = open();

  await write(bytes(cutFixture));
  await write(text("\x1b[10;64HX"));

  expect(covers().find(entry => entry.line === 9)?.options.width).toBe(1);
});

it("u5984d_a_reopened_terminal_redraws_every_picture", async () => {
  const { emulator, terminal, drawn, live, write } = open();
  const cells = bytes(cutFixture).slice(text(`\x1b]7503;picture;i=7161573;p=0;path=${PATH};a=T;U=1;c=60;r=5\x1b\\`).length);

  emulator.setPictures?.({ 7161573: PATH });
  await write(cells);

  expect(live().map(entry => [entry.line, entry.options.x, entry.options.width])).toEqual([9, 10, 11, 12, 13].map(line => [line, 2, 60]));

  const element = document.createElement("div");

  live()[4]?.paint(element);
  expect(element.querySelector("img")?.style.top).toBe("-400%");

  await write(text("\r\n".repeat(80)));

  expect(terminal.buffer.active.viewportY).toBeGreaterThan(13);
  expect(live()).toHaveLength(0);
  expect(drawn).toHaveLength(10);
});

it("u5984e_a_direct_placement_draws_at_the_saved_cursor", async () => {
  const { terminal, live, write } = open();
  const picture = (path: string, keep: string) => `\x1b7\x1b[5;11H\x1b]7503;picture;i=3;p=0;path=${path};a=T;c=9;r=5${keep}\x1b\\\x1b8`;

  await write(text("\x1b[2;3H"));
  await write(text(picture("/data/pictures/1/a.png", ";C=1")));

  expect(live().map(entry => [entry.line, entry.options.x, entry.options.width, entry.options.height])).toEqual([[4, 10, 9, 5]]);
  expect([terminal.buffer.active.cursorX, terminal.buffer.active.cursorY]).toEqual([2, 1]);

  await write(text(picture("/data/pictures/1/b.png", ";C=1")));

  const frames = live();

  expect(frames).toHaveLength(1);

  const element = document.createElement("div");

  frames[0]?.paint(element);
  await settle();
  expect(element.querySelector("img")?.src).toBe("blob:asset://localhost/data/pictures/1/b.png");

  await write(text("\x1b]7503;delete;a=d;d=I;i=3\x1b\\"));
  expect(live()).toHaveLength(0);
});

it("u5984e_a_direct_placement_without_c_equals_1_moves_the_cursor_past_it", async () => {
  const { terminal, live, write } = open();

  await write(text("\x1b[3;4H\x1b]7503;picture;i=3;p=0;path=/data/pictures/1/a.png;a=T;c=9;r=5\x1b\\"));

  expect(live()).toHaveLength(1);
  expect([terminal.buffer.active.cursorX, terminal.buffer.active.cursorY]).toEqual([12, 6]);
});

it("u5984n_a_placement_loads_its_picture_file_once_while_in_view (dc9841f_a_reconcile_reuses_the_mounted_picture_element)", async () => {
  const { terminal, live, write } = open();
  const created = vi.spyOn(document, "createElement");
  const images = () => created.mock.calls.filter(([tag]) => tag === "img").length;
  const mounted = new Map<Drawn, HTMLElement>();

  const paintAll = () => live().forEach(entry => {
    const div = mounted.get(entry) ?? document.createElement("div");

    mounted.set(entry, div);
    entry.paint(div);
  });

  await write(bytes(cutFixture));
  created.mockClear();
  paintAll();
  expect(images()).toBe(5);
  created.mockClear();
  paintAll();
  terminal.refresh(0, 59);
  await frame();
  paintAll();

  expect(images()).toBe(0);
});

it("u5984o_a_picture_off_the_viewport_holds_no_decoded_image", async () => {
  const { emulator, terminal, live, write } = open();
  const mounted: HTMLElement[] = [];

  const decoded = () => mounted.reduce((total, div) => total + div.querySelectorAll("img[src]").length, 0);

  const paintAll = () => live().forEach((entry) => {
    const div = document.createElement("div");

    mounted.push(div);
    document.body.append(div);

    entry.paint(div);
  });

  await write(bytes(cutFixture));
  paintAll();
  await settle();
  expect(decoded()).toBe(5);

  await write(text("\r\n".repeat(200)));
  expect(live()).toHaveLength(0);
  expect(decoded()).toBe(0);
  await settle();
  expect(revoked).toEqual([`blob:asset://localhost${PATH}`]);

  terminal.scrollToTop();
  await frame();
  mounted.length = 0;
  paintAll();
  await settle();
  expect(decoded()).toBe(5);

  emulator.dispose();
  expect(decoded()).toBe(0);
  await settle();
  expect(revoked).toHaveLength(2);

  mounted.forEach(div => div.remove());
});

it("u5984p_a_replay_draws_each_slice_without_a_layout_read", async () => {
  const { live, terminal, write } = open();
  const screen = document.createElement("div");

  screen.className = "xterm-screen";
  const host = document.createElement("div");

  host.append(screen);
  vi.spyOn(terminal, "element", "get").mockReturnValue(host);

  const reads = vi.spyOn(screen, "clientWidth", "get");
  const created = vi.spyOn(document, "createElement");

  await write(text("\x1b[?1049h"));
  await write(bytes(cutFixture));
  created.mockClear();
  live().forEach(entry => entry.paint(document.createElement("div")));

  const made = created.mock.results.flatMap(result => result.value instanceof HTMLImageElement ? [result.value] : []);

  expect(made).toHaveLength(5);
  expect(reads).toHaveBeenCalledTimes(1);
});

it("u5984p_a_stream_of_writes_draws_its_pictures_once_it_settles", async () => {
  const { live, write } = open();

  for (let n = 0; n < 5; n += 1) await write(text("x\r\n"));

  await write(bytes(cutFixture));
  expect(live()).toHaveLength(0);
  await new Promise(resolve => setTimeout(resolve, 250));
  expect(live()).toHaveLength(5);
});

it("u5984s_closing_a_terminal_cancels_only_its_own_pending_redraw", async () => {
  const raf = vi.spyOn(window, "requestAnimationFrame").mockReturnValue(7);

  const frames = open();
  const clear = vi.spyOn(window, "clearTimeout");
  const cancel = vi.spyOn(window, "cancelAnimationFrame");

  await new Promise<void>(resolve => frames.emulator.write(text("x"), resolve));
  frames.emulator.dispose();
  expect(cancel).toHaveBeenCalledWith(7);
  expect(clear).not.toHaveBeenCalledWith(7);
  raf.mockRestore();
  clear.mockRestore();
  cancel.mockRestore();

  const real = window.setTimeout.bind(window);

  // SAFETY: the stand-in forwards each call to the real `setTimeout` and reports the shared id 7.
  vi.spyOn(window, "setTimeout").mockImplementation(((...args: Parameters<typeof setTimeout>) => {
    real(...args);

    return 7;
  }) as never);

  const timers = open();

  for (let n = 0; n < 8; n += 1) await timers.write(text("x\r\n"));

  const cancelled = vi.spyOn(window, "cancelAnimationFrame");
  const cleared = vi.spyOn(window, "clearTimeout");

  timers.emulator.dispose();
  expect(cleared).toHaveBeenCalledWith(7);
  expect(cancelled).not.toHaveBeenCalledWith(7);
});

const [tauriConf = "{}"] = Object.values(import.meta.glob<string>("../../../../apps/desktop/src-tauri/tauri.conf.json", { query: "?raw", import: "default", eager: true }));

it("u5984q_the_picture_url_is_one_the_csp_allows", () => {
  const conf = v.parse(v.object({ app: v.object({ security: v.object({ csp: v.optional(v.nullable(v.string())) }) }) }), JSON.parse(tauriConf));
  const url = new URL(pictureUrl(PATH));
  const imgSrc = /(?:^|;)\s*img-src\s+([^;]*)/.exec(conf.app.security.csp ?? "img-src asset: http://asset.localhost")?.[1]?.split(/\s+/);

  expect(imgSrc).toContain(url.protocol);
  expect(imgSrc).toContain("http://asset.localhost");
});

it("u5984o_a_stream_loads_no_picture_that_scrolls_past_before_it_settles", async () => {
  const { live, write } = open();

  for (let n = 0; n < 6; n += 1) await write(text("x\r\n"));

  await write(bytes(cutFixture));
  await write(text("\r\n".repeat(200)));
  await new Promise(resolve => setTimeout(resolve, 350));
  expect(live()).toHaveLength(0);
});

it("u5984o_a_picture_in_view_draws_while_small_writes_continue", async () => {
  const { live, write } = open();

  for (let n = 0; n < 6; n += 1) await write(text("x\r\n"));

  await write(bytes(cutFixture));

  const spin = setInterval(() => void write(text("\x1b[1;1H.")), 20);

  try {
    await vi.waitFor(() => expect(live()).toHaveLength(5), { timeout: 2000 });
  } finally {
    clearInterval(spin);
  }
});

it("dc9841f_the_extent_grows_with_the_scrollback_without_a_scan", async () => {
  const { terminal, live, write } = open();

  await write(bytes(cutFixture));
  expect(live()).toHaveLength(5);

  await write(text("\r\n".repeat(400)));
  const read = vi.spyOn(terminal.buffer.active, "getLine");

  await write(text("more\r\n"));
  expect(terminal.buffer.active.length).toBeGreaterThan(400);
  expect(Math.max(0, ...read.mock.calls.map(([line]) => line))).toBeGreaterThan(400);
  expect(read.mock.calls.filter(([line]) => line < 300)).toHaveLength(0);
});

const viewPicture = (row: number, cut = "") => `\x1b[${row};3H\x1b]7503;picture;i=3;p=0;path=/data/pictures/1/a.png;a=T;c=9;r=5;C=1${cut}\x1b\\`;

const image = (entry: Drawn | undefined) => {
  const element = document.createElement("div");

  entry?.paint(element);

  return element.querySelector("img");
};

it("oe9_a_picture_partly_off_the_top_shows_its_remaining_rows_at_their_own_size", async () => {
  const { live, write } = open();

  await write(text(viewPicture(1, ";from=2;to=5")));

  const [entry] = live();
  const shown = image(entry);

  expect([entry?.line, entry?.options.height]).toEqual([0, 3]);
  expect(Number.parseFloat(shown?.style.top ?? "")).toBeCloseTo(-200 / 3, 3);
  expect(Number.parseFloat(shown?.style.height ?? "")).toBeCloseTo(500 / 3, 3);
});

it("oe9_a_picture_that_moves_a_row_keeps_its_loaded_element", async () => {
  const { live, write } = open();

  await write(text(viewPicture(5)));

  const before = image(live()[0]);

  await write(text(viewPicture(4)));

  const moved = live().at(-1);

  expect(moved?.line).toBe(3);
  expect(image(moved)).toBe(before);
  expect(live()).toHaveLength(1);
});

it("oe9_a_view_moves_its_picture_with_its_rows_on_every_frame_of_a_stream", async () => {
  const { live, write } = open(true);

  await write(text(viewPicture(20)));
  live().forEach(image);

  for (let row = 19; row > 9; row -= 1) {
    await write(text(viewPicture(row)));
    live().slice(-1).forEach(image);
    expect(live().map(entry => entry.line)).toEqual([row - 1]);
  }
});
