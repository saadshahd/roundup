import { afterAll, beforeAll, expect, it } from "vitest";
import { chromePath, openPage } from "../testing/chromePage";
import type { ChromePage } from "../testing/chromePage";

let page: ChromePage;

beforeAll(async () => {
  const found = chromePath();

  if (!found) throw new Error("OE3 needs a Chrome binary: set CHROME_PATH");

  page = await openPage(found);
  await page.load("/harness.html", 1512, 950);
}, 120_000);

afterAll(async () => { await page?.close(); });

it("oe3_a_painter_that_changes_size_keeps_its_glyph_pages_and_paints_as_a_new_one", async () => {
  const seen = await page.call<{ made: number; inked: boolean[]; same: boolean[] }>(`async () => {
    const { createViewEmulators } = await import("/src/terminal/viewPainters.ts");
    const { viewedTerminal } = await import("/src/testing/viewFrames.ts");
    const hosts = [];
    const open = async name => {
      const host = document.createElement("div");
      host.style.cssText = "position:fixed;left:0;top:0;width:900px;height:500px;z-index:9999;display:grid";
      document.body.append(host);
      hosts.push(host);
      const emulator = createViewEmulators()(name);
      emulator.show(host, false);
      while (!host.querySelector(".xterm-link-layer")) await new Promise(done => setTimeout(done, 20));
      return { host, emulator };
    };
    const paint = ({ emulator }, cols, rows) => new Promise(done => emulator.write(new TextEncoder().encode(viewedTerminal("t", { cols, rows, lines: ["Ag" + cols + " glyphs {}"] }).frame().replace("\\x07", "\\x07\\x1b]104\\x1b\\\\\\x1b]110\\x1b\\\\\\x1b]111\\x1b\\\\")), done));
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
    const settled = async (painter, cols, rows) => {
      await paint(painter, cols, rows);
      let last = "";
      for (;;) {
        const next = drawn(painter);
        if (next === last) return next;
        last = next;
        await new Promise(done => setTimeout(done, 50));
      }
    };

    const used = await open("used");
    await settled(used, 80, 24);

    const create = document.createElement;
    let made = 0;
    document.createElement = function (name, ...rest) {
      if (name === "canvas") made += 1;
      return create.call(this, name, ...rest);
    };
    for (let turn = 0; turn < 6; turn += 1) await paint(used, turn % 2 ? 80 : 60, turn % 2 ? 24 : 12);
    document.createElement = create;

    const inked = [], same = [];
    for (const size of [13, 19]) {
      const fresh = await open("fresh" + size);
      for (const painter of [used, fresh]) painter.emulator.setFontSize(size);
      const [old, next] = [await settled(used, 60, 12), await settled(fresh, 60, 12)];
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
