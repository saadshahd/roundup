import { webkit, type Browser } from "playwright";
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

it("af14_an_open_drafts_text_takes_typing", async () => {
  const page = await engine.newPage();

  await page.goto(new URL("/harness.html", server.resolvedUrls.local[0]).href);
  await page.waitForFunction(() => window.__fake !== undefined);
  await page.evaluate(async () => {
    const fake = window.__fake;
    const tree = await fake.app.handlers["rail.tree"]?.(null) ?? [];

    fake.app.handlers["feedback.drafts"] = () => [{ id: "d1", text: "first", tool: "rup", calls: [{ time: 1, agent: "b", error: "boom", input: "{}" }], notes: [] }];
    fake.app.handlers["rail.tree"] = () => tree.map((node, index) => index === 0 ? { ...node, feedback_drafts: 1 } : node);
    fake.app.emit({ name: "rail.changed", actor: { kind: "user", id: "user", parent: null } });
  });
  await page.getByRole("button", { name: "1 report drafted" }).click();
  await page.locator(".reports-pane button[data-button=row-action]").first().click();

  const field = page.locator(".reports-pane textarea");

  await field.click();
  await page.keyboard.press("End");
  await page.keyboard.type(" and more");

  await expect.poll(() => field.inputValue()).toBe("first and more");
}, 60_000);
