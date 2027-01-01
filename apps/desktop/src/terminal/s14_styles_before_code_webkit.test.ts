import { extname } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { webkit } from "playwright";
import { build } from "vite";
import { expect, it } from "vitest";

const TYPES = new Map([[".html", "text/html"], [".js", "text/javascript"], [".css", "text/css"]]);

it("s14_the_app_reads_its_text_size_with_late_stylesheets", async () => {
  const built = await build({
    configFile: false,
    logLevel: "silent",
    build: { write: false },
    plugins: [{
      name: "font-size-alone",
      enforce: "pre",
      load: (id) => id.endsWith("/src/main.tsx") ? 'import { DEFAULT_FONT_SIZE } from "./terminal/fontSize"; window.fontSize = DEFAULT_FONT_SIZE;' : null,
    }],
  });

  if (!("output" in built)) throw new Error("the page built to more than one output");

  const files = new Map(built.output.map(file => [`/${file.fileName}`, file.type === "chunk" ? file.code : Buffer.from(file.source)]));
  const engine = await webkit.launch();

  try {
    const page = await engine.newPage();

    await page.route("http://app.test/**", async (route) => {
      const { pathname } = new URL(route.request().url());
      const body = files.get(pathname);

      if (pathname.endsWith(".css")) await sleep(500);
      await route.fulfill(body === undefined ? { status: 404 } : { body, contentType: TYPES.get(extname(pathname)) ?? "application/octet-stream" });
    });
    await page.goto("http://app.test/index.html");

    expect(await page.evaluate("window.fontSize")).toBeGreaterThan(0);
  } finally { await engine.close(); }
}, 60_000);
