import { webkit, type Browser, type Page } from "playwright";
import { existsSync } from "node:fs";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { messageFaults } from "../testing/messageFaults";
import { appServer, type AppServer } from "../testing/appServer";

const run = existsSync(webkit.executablePath()) ? describe : describe.skip;

const KINDS = ["todo", "error", "extension", "retry", "update", "deleted", "clearedOne", "clearedMany", "clearedKept"] as const;

type Kind = (typeof KINDS)[number];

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

const clearing = (names: string[], refused: string[]) => `(async () => {
  const app = window.__fake.app;
  const user = { kind: 'user', id: 'you', parent: null };
  const ids = ['tokens', 'logins', 'docs'];

  for (const id of ids) {
    const door = (await app.rpc('rail.tree', {})).find(node => node.id === id);
    const status_revision = String(BigInt(door.status_revision ?? '0') + 1n);
    window.__fake.emit({ actor: user, name: 'agent.status', data: { attempt: door.attempt ?? '1', status_revision, id, status: { kind: 'idle', label: 'ready', since: Date.now(), finished: '1' } } });
  }

  const item = (id, reason) => reason ? { kind: 'agent', id, name: id, reason } : { kind: 'agent', id, name: id === 'tokens' ? 'Invoice Export' : id };
  const cleared = ${JSON.stringify(names)}.map(id => item(id));
  const refused = ${JSON.stringify(refused)}.map(id => item(id, 'asking'));
  app.handlers['workstream.clear_finished'] = () => ({ cleared, refused, summary: '', operation: 'op-1' });
  return true;
})()`;

const CLEARED = {
  clearedOne: clearing(["tokens"], []),
  clearedMany: clearing(["tokens", "logins", "docs"], []),
  clearedKept: clearing(["tokens", "logins"], ["docs"]),
} as const;

const raise = async (kind: Kind) => {
  if (kind === "deleted") {
    await page.focus(".shelf .todo-row-button");
    await page.keyboard.press("d");
  } else if (kind === "error") {
    await page.evaluate(`window.__fake.failNext(-32001, "${LONG} ${LONG}", "todo.reorder")`);
    await page.focus(".shelf .todo-row-button");
    await page.keyboard.press("Alt+ArrowDown");
  } else if (kind === "clearedOne" || kind === "clearedMany" || kind === "clearedKept") {
    await page.evaluate(CLEARED[kind]);
    await page.click('[data-id="auth"] .name');
    await page.keyboard.press("ArrowRight");
    await page.waitForSelector("[data-id=docs]");

    for (const id of ["tokens", "logins", "docs", "auth"]) await page.click(`[data-id="${id}"] .name`);

    await page.hover('[data-id="auth"]');
    await page.click('[data-id="auth"] [data-slot="more"] button');
    await page.evaluate("window.__fake.app.pickMenu('Clear done')");
    await page.waitForSelector(".rail-clear-done");
    await page.keyboard.press("Enter");
  } else if (kind === "update") {
    await page.evaluate(`window.__fake.app.emitUpdates({ roundup: { version: "0.41.0", ready: "0.42.0" }, core: { version: "0.1.23", ready: null } })`);
  } else if (kind === "retry") {
    await page.evaluate(`(() => {
      window.__fake.app.handlers['rail.tree'] = () => { throw new Error('${LONG} Retry to read again.'); };
      window.__fake.emit({ actor: { kind: 'user', id: 'you', parent: null }, name: 'rail.changed' });
    })()`);
  } else await page.evaluate(`(async () => {
  const f = window.__fake;
  const nodes = await f.app.rpc("rail.tree", null);
  const agent = nodes.find(node => node.kind === "agent" && node.status?.kind === "working");
  if ("${kind}" === "extension") f.emit({ actor: { kind: "user", id: "you", parent: null }, name: "extension.problem", data: { extension: "roundup.toml", cause: "line 12: ${LONG}" } });
  else {
    const todo = (await f.app.rpc("todo.list", null)).find(todo => todo.creator.kind === "user");
    f.emit({ actor: { kind: "agent", id: agent.id, parent: null }, name: "todo.updated", data: todo });
  }
})()`);
};

run("wb9 the passing message beside the queue", () => {
  for (const width of [1280, 1512]) for (const kind of KINDS) {
    it(`wb9_every_message_fits_the_bar: ${kind} at ${width}`, async () => {
      page = await browser.newPage({ viewport: { width, height: 820 }, colorScheme: "dark" });

      try {
        await page.goto(new URL(`/harness.html?view=workstreams&seed=tree-40${kind === "deleted" || kind === "error" ? "&items=1&tabs=1" : ""}`, server.resolvedUrls.local[0]).href);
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
