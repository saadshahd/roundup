import { webkit, type Browser, type Page } from "playwright";
import { afterAll, beforeAll, expect, it } from "vitest";
import { appServer, type AppServer } from "../testing/appServer";

let server: AppServer;

let engine: Browser;

beforeAll(async () => {
  server = await appServer();
  engine = await webkit.launch();
}, 90_000);

afterAll(async () => {
  await engine?.close();
  await server?.close();
});

const open = async (setup: string): Promise<Page> => {
  const page = await engine.newPage({ viewport: { width: 1200, height: 900 } });

  await page.goto(new URL("/harness.html", server.resolvedUrls.local[0]).href);
  await page.waitForFunction(() => window.__fake !== undefined);
  await page.evaluate(setup);
  await page.waitForSelector("[data-id=w]");

  return page;
};

const reach = (card: string, labels: string[]) => `(() => {
  const box = document.querySelector(${JSON.stringify(card)});
  const inside = ${JSON.stringify(labels)}.map(label => {
    const button = [...box.querySelectorAll("button")].find(each => each.textContent.trim() === label);
    const a = button.getBoundingClientRect();
    const b = box.getBoundingClientRect();
    return a.top >= b.top && a.bottom <= b.bottom + 0.5 && a.bottom <= innerHeight;
  });
  return { inside, top: box.getBoundingClientRect().top };
})()`;

const scrolled = (selector: string) => `(() => { const list = document.querySelector(${JSON.stringify(selector)}); list.scrollTop = list.scrollHeight; return true; })()`;

const fillers = `const { agent, workstream } = await import("/src/testing/nodes.ts");
  const later = (id, over) => agent(id, "idle", "ready", { status: { kind: "idle", label: "ready", since: Date.now(), finished: "1" }, ...over });
  const rows = [];
  for (let i = 0; i < 18; i += 1) rows.push(agent("f" + i, "working", "working", { order: i }));`;

it("cd12257b_the_clear_done_buttons_stay_in_the_card_on_open_and_after_scrolling", async () => {
  const page = await open(`(async () => {
    ${fillers}
    rows.push(workstream("w", { order: 99 }));
    for (let i = 0; i < 40; i += 1) rows.push(later("a" + i, { parent: "w", order: i }));
    const app = window.__fake.app;
    app.handlers["rail.tree"] = () => rows;
    app.handlers["workstream.clear_finished"] = () => ({
      cleared: Array.from({ length: 37 }, (_, i) => ({ kind: "agent", id: "a" + i, name: "agent-number-" + i })),
      refused: Array.from({ length: 3 }, (_, i) => ({ kind: "agent", id: "a" + (37 + i), name: "asker-" + i, reason: "asking" })),
      summary: "", operation: "op-1",
    });
    window.__fake.emit({ actor: { kind: "user", id: "user", parent: null }, name: "rail.changed" });
    return true;
  })()`);

  try {
    await page.evaluate(`(async () => { for (let i = 0; i < 40; i += 1) { document.querySelector("[data-id=a" + i + "] .name")?.click(); await new Promise(r => setTimeout(r, 0)); } return true; })()`);
    await page.locator("[data-id=w]").click({ button: "right" });
    await page.evaluate("window.__fake.app.pickMenu('Clear done')");
    await page.waitForSelector(".rail-clear-done li");

    const opened = await page.evaluate<{ inside: boolean[]; top: number }>(reach(".rail-clear-done", ["Keep", "Clear 37"]));

    expect(opened.top).toBeGreaterThan(200);
    expect(opened.inside).toEqual([true, true]);

    await page.evaluate(scrolled(".rail-clear-lists"));

    expect((await page.evaluate<{ inside: boolean[] }>(reach(".rail-clear-done", ["Keep", "Clear 37"]))).inside).toEqual([true, true]);
  } finally {
    await page.close();
  }
}, 60_000);

it("cd12257b_the_unsent_discard_stays_in_the_card_on_open_and_after_scrolling", async () => {
  const page = await open(`(async () => {
    ${fillers}
    rows.push(workstream("w", { order: 99, unreachable: "write failed" }));
    const app = window.__fake.app;
    const user = { kind: "user", id: "user", parent: null };
    const queued = Array.from({ length: 40 }, (_, i) => ({ id: i + 1, from: user, to: "w", kind: "note", replyTo: null, reason: null, status: "pending", body: "note " + i + " " + "long ".repeat(20), at: Date.now() }));
    app.handlers["rail.tree"] = () => rows;
    app.handlers["message.list"] = () => queued;
    window.__fake.emit({ actor: user, name: "rail.changed" });
    return true;
  })()`);

  try {
    await page.locator("[data-id=w] [data-slot=unsent] button").click();
    await page.getByRole("button", { name: /from/ }).click();
    await page.waitForSelector(".rail-unsent-messages li");

    const opened = await page.evaluate<{ inside: boolean[]; top: number }>(reach(".rail-unsent", ["Discard all 40"]));

    expect(opened.top).toBeGreaterThan(200);
    expect(opened.inside).toEqual([true]);

    await page.evaluate(scrolled(".rail-unsent-messages"));

    expect((await page.evaluate<{ inside: boolean[] }>(reach(".rail-unsent", ["Discard all 40"]))).inside).toEqual([true]);
  } finally {
    await page.close();
  }
}, 60_000);
