import { afterAll, beforeAll, expect, it } from "vitest";
import { chromePath, openPage } from "../testing/chromePage";
import type { ChromePage } from "../testing/chromePage";

let page: ChromePage;

beforeAll(async () => {
  const found = chromePath();

  if (!found) throw new Error("U8892l needs a Chrome binary: set CHROME_PATH");

  page = await openPage(found);
  await page.load("/harness.html", 1512, 950);
}, 120_000);

afterAll(async () => { await page?.close(); });

it("u8892l_a_terminal_that_changes_size_keeps_its_glyph_pages_and_paints_as_a_new_one", async () => {
  const seen = await page.call<{ made: number; inked: boolean[]; same: boolean[] }>(`async () => {
    const { createXtermEmulators } = await import("/src/terminal/emulator.ts");
    const hosts = [];
    const open = async name => {
      const host = document.createElement("div");
      host.style.cssText = "position:fixed;left:0;top:0;width:900px;height:500px;z-index:9999;display:grid;grid-template:minmax(0,1fr)/minmax(0,1fr)";
      document.body.append(host);
      hosts.push(host);
      const emulator = createXtermEmulators()(name);
      await emulator.ready;
      emulator.show(host, false);
      while (!host.querySelector(".xterm-link-layer")) await new Promise(done => setTimeout(done, 20));
      return { host, emulator };
    };
    const paint = async ({ host, emulator }, width) => {
      host.style.width = width + "px";
      const { cols } = emulator.fit();
      await new Promise(done => emulator.write(new TextEncoder().encode("\\x1b[2J\\x1b[HAg" + cols + " glyphs {}"), done));
    };
    const drawn = ({ host, emulator }) => {
      const screen = host.querySelector(".xterm-screen canvas:not(.xterm-link-layer)");
      const copy = document.createElement("canvas");
      emulator.redraw();
      copy.width = screen.width;
      copy.height = screen.height;
      const context = copy.getContext("2d");
      context.drawImage(screen, 0, 0);
      return [...context.getImageData(0, 0, 400, 20).data].join();
    };
    const settled = async (painter, width) => {
      await paint(painter, width);
      let last = "";
      for (;;) {
        const next = drawn(painter);
        if (next === last) return next;
        last = next;
        await new Promise(done => setTimeout(done, 50));
      }
    };

    const used = await open("used");
    await settled(used, 900);

    const create = document.createElement;
    let made = 0;
    document.createElement = function (name, ...rest) {
      if (name === "canvas") made += 1;
      return create.call(this, name, ...rest);
    };
    for (let turn = 0; turn < 6; turn += 1) await paint(used, turn % 2 ? 900 : 600);
    document.createElement = create;

    const inked = [], same = [];
    for (const size of [13, 19]) {
      const fresh = await open("fresh" + size);
      for (const painter of [used, fresh]) painter.emulator.setFontSize(size);
      const [old, next] = [await settled(used, 600), await settled(fresh, 600)];
      inked.push(new Set(old.split(",")).size > 8);
      same.push(old === next);
      fresh.emulator.dispose();
    }
    used.emulator.dispose();
    for (const host of hosts) host.remove();
    return { made, inked, same };
  }`);

  expect(seen).toEqual({ made: 0, inked: [true, true], same: [true, true] });
}, 60_000);
