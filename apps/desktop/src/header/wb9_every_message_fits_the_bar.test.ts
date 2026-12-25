import { webkit, type Browser, type Page } from "playwright";
import { existsSync } from "node:fs";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { messageFaults } from "../testing/messageFaults";
import { appServer, type AppServer } from "../testing/appServer";

const run = existsSync(webkit.executablePath()) ? describe : describe.skip;

type Kind = "todo" | "error" | "extension";

const LONG = "Review the requested workspace changes and preserve the current work before continuing.";

let server: AppServer;

let browser: Browser;

let page: Page;

beforeAll(async () => {
  server = await appServer();
  browser = await webkit.launch();
}, 90_000);

afterAll(async () => {
  await browser?.close();
  await server?.close();
});

const raise = (kind: Kind) => page.evaluate(`(async () => {
  const f = window.__fake;
  const nodes = await f.app.rpc("rail.tree", null);
  const agent = nodes.find(node => node.kind === "agent" && node.status?.kind === "working");
  if ("${kind}" === "extension") f.emit({ actor: { kind: "user", id: "you", parent: null }, name: "extension.problem", data: { extension: "roundup.toml", cause: "line 12: ${LONG}" } });
  else if ("${kind}" === "todo") {
    const todo = (await f.app.rpc("todo.list", null)).find(todo => todo.creator.kind === "user");
    f.emit({ actor: { kind: "agent", id: agent.id, parent: null }, name: "todo.updated", data: todo });
  } else f.setStatus(agent.id, "error", "${LONG} ${LONG}");
})()`);

run("wb9 the passing message beside the queue", () => {
  for (const width of [1280, 1512]) for (const kind of ["todo", "error", "extension"] as const) {
    it(`wb9_every_message_fits_the_bar: ${kind} at ${width}`, async () => {
      page = await browser.newPage({ viewport: { width, height: 820 }, colorScheme: "dark" });

      try {
        await page.goto(new URL("/harness.html?view=workstreams&seed=tree-40", server.resolvedUrls.local[0]).href);
        await page.waitForFunction("Boolean(window.__fake) && document.querySelector('.next-slot') !== null");
        await raise(kind);
        await page.waitForSelector(".app-toast");
        await page.waitForTimeout(400);

        expect(await page.evaluate(messageFaults, kind)).toEqual([]);
      } finally {
        await page.close();
      }
    }, 60_000);
  }
});
