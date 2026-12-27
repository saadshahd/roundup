import { afterAll, beforeAll, expect, it } from "vitest";
import { chromePath, openPage } from "../testing/chromePage";
import type { ChromePage } from "../testing/chromePage";

let page: ChromePage;

beforeAll(async () => {
  const found = chromePath();

  if (!found) throw new Error("OE5 needs a Chrome binary: set CHROME_PATH");

  page = await openPage(found);
  await page.load("/harness.html", 1512, 950);
}, 120_000);

afterAll(async () => { await page?.close(); });

type Cell = { x: number; y: number };

const ADDRESS = `https://example.com/${"p".repeat(300)}/end`;

const show = async (extra: string[], modes = "", alternate = false) => {
  await page.call(`async (extra, modes, alternate) => {
    const { createViewEmulators } = await import("/src/terminal/viewPainters.ts");
    const { viewedTerminal } = await import("/src/testing/viewFrames.ts");
    window.__view?.emulator.dispose();
    window.__view?.host.remove();
    const host = document.createElement("div");
    host.style.cssText = "position:fixed;left:100px;top:100px;width:700px;height:500px;z-index:9999;display:grid";
    document.body.append(host);
    const emulator = createViewEmulators(undefined, () => { throw new Error("DOM renderer requested by observer"); })("t");
    const size = emulator.show(host, false);
    const viewed = viewedTerminal("t", { ...size, lines: [...Array.from({ length: 1000 }, (_, line) => "line " + line), ...extra] });
    const view = { emulator, host, size, asked: [], sent: [], links: [], pending: 0, most: 0 };
    const paint = () => new Promise(done => emulator.write(new TextEncoder().encode(viewed.frame()), done));
    emulator.onInput(bytes => view.sent.push(new TextDecoder().decode(bytes)));
    emulator.onLink(text => view.links.push(text));
    emulator.view.connect({
      scroll: async line => {
        view.asked.push(line);
        view.most = Math.max(view.most, ++view.pending);
        await new Promise(done => setTimeout(done, 5));
        viewed.scroll(line);
        view.pending--;
        void paint();
      },
      text: async (from, to) => viewed.text({ from, to }),
    });
    viewed.modes(modes);
    viewed.alternate(alternate);
    await paint();
    emulator.redraw();
    window.__view = view;
  }`, extra, modes, alternate);
};

const cell = (row: number, col: number) => page.call<Cell>(`(row, col) => {
  const box = window.__view.host.querySelector(".xterm-screen").getBoundingClientRect();
  const { cols, rows } = window.__view.size;

  return { x: box.left + (col + 0.5) * box.width / cols, y: box.top + (row + 0.5) * box.height / rows };
}`, row, col);

const PLACE = `Number(window.__view.host.querySelector(".xterm-rows > div").textContent.trim().slice(5))`;

const place = () => page.call<number>(`() => ${PLACE}`);

const rows = () => page.call<number>("() => window.__view.size.rows");

it("oe5_a_wheel_moves_the_view_and_the_scrollbar_follows_its_place", async () => {
  await show([]);

  const over = await cell(3, 3);
  const before = await place();

  await page.wheel(over.x, over.y, -100);
  await page.until(`() => window.__view.asked.length > 0 && window.__view.pending === 0 && ${PLACE} < ${before}`);
  expect(before - await place()).toBeLessThan(6);
  expect(await page.call("() => [window.__view.most, window.__view.sent.length, window.__view.emulator.isAtBottom()]")).toEqual([1, 0, false]);

  for (let notch = 0; notch < 4; notch += 1) await page.wheel(over.x, over.y, 100);

  await page.until("() => window.__view.emulator.isAtBottom() && window.__view.asked.at(-1) === null && window.__view.pending === 0");
  await page.until(`() => ${PLACE} === ${before}`);
}, 60_000);

it.each([
  ["a program that reads the mouse", "\x1b[?1000h\x1b[?1006h", false, "\x1b[<64;4;4M"],
  ["the alternate screen", "", true, "\x1b[A"],
] as const)("oe5_the_wheel_goes_to_%s", async (_name, modes, alternate, bytes) => {
  await show([], modes, alternate);

  const over = await cell(3, 3);

  await page.wheel(over.x, over.y, -100);
  await page.until("() => window.__view.sent.length > 0");
  expect((await page.call<string>("() => window.__view.sent.join('')")).replaceAll(bytes, "")).toBe("");
  expect(await page.call("() => window.__view.asked")).toEqual([]);
}, 60_000);

it("oe6_a_drag_past_the_top_edge_scrolls_and_its_copy_has_every_line", async () => {
  await show([]);

  const from = await cell(5, 0);
  const above = await cell(-3, 0);
  const start = await place() + 5;

  await page.pointer("move", from.x - 3, from.y);
  await page.pointer("down", from.x - 3, from.y);
  await page.pointer("move", above.x, from.y - 20);
  await page.pointer("move", above.x - 3, above.y);
  await page.until("() => window.__view.asked.length > 4");
  await page.pointer("up", above.x - 3, above.y);
  await page.until("() => window.__view.pending === 0");

  const lines = (await page.call<string>("async () => window.__view.emulator.copyText()")).split("\n").filter(Boolean);
  const first = Number(lines[0]?.slice(5));

  expect(first).toBeLessThan(start - await rows());
  expect(lines).toEqual(Array.from({ length: start - first }, (_, line) => `line ${first + line}`));
}, 60_000);

it.each([["top", 0], ["bottom", 1]] as const)("oe7_a_link_wrapped_past_the_%s_edge_opens_whole", async (_edge, below) => {
  const count = await page.call<number>("() => window.__view?.size.rows ?? 0") || 30;

  await show([ADDRESS, ...Array.from({ length: count - 2 }, (_, line) => `after ${line}`), ...below ? Array.from({ length: 40 }, () => "more") : []]);

  if (below) await page.call(`async rows => { window.__view.emulator.restoreScroll({ line: 1000 - rows + 2, anchor: "" }); }`, count);

  await page.until(`row => window.__view.pending === 0 && window.__view.host.querySelectorAll(".xterm-rows > div")[row].textContent.includes("ppp")`.replaceAll("row]", `${below ? count - 1 : 0}]`).replace("row =>", "() =>"));

  const on = await cell(below ? count - 1 : 0, 6);
  const beside = await cell(4, 60);

  for (let tries = 0; tries < 2; tries += 1) {
    await page.pointer("move", beside.x, beside.y);
    await page.pointer("move", on.x, on.y);
    await new Promise((done) => setTimeout(done, 100));
  }

  await page.click(on.x, on.y);
  await page.until("() => window.__view.links.length > 0");
  expect(await page.call("() => window.__view.links")).toEqual([{ kind: "url", url: ADDRESS }]);
}, 60_000);
