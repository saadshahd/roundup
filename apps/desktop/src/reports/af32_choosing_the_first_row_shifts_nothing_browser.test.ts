import { chromium, type Browser } from "playwright";
import { afterAll, beforeAll, expect, it } from "vitest";
import { chromePath } from "../testing/chromePage";
import { appServer, type AppServer } from "../testing/appServer";

let server: AppServer;

let engine: Browser;

beforeAll(async () => {
  server = await appServer();
  const executablePath = chromePath();

  engine = await (executablePath === undefined ? chromium.launch() : chromium.launch({ executablePath }));
}, 90_000);

afterAll(async () => {
  await engine?.close();
  await server?.close();
});

it("af32_choosing_the_first_row_shifts_nothing", async () => {
  const page = await engine.newPage();

  await page.goto(new URL("/harness.html", server.resolvedUrls.local[0]).href);
  await page.waitForFunction(() => window.__fake !== undefined);
  await page.evaluate(async () => {
    const fake = window.__fake;
    const tree = await fake.app.handlers["rail.tree"]?.(null) ?? [];
    const draft = (id: string, time: number) => ({ id, text: id, tool: "rup", calls: [{ time, agent: "b", error: "boom", input: "{}" }], notes: [] });

    fake.app.handlers["feedback.drafts"] = () => [draft("d1", 3), draft("d2", 2), draft("d3", 1)];
    fake.app.handlers["rail.tree"] = () => tree.map((node, index) => index === 0 ? { ...node, feedback_drafts: 3 } : node);
    fake.app.emit({ name: "rail.changed", actor: { kind: "user", id: "user", parent: null } });
  });
  await page.getByRole("button", { name: "3 reports drafted" }).click();

  await page.locator(".reports-row").first().waitFor();

  const row = page.locator(".reports-row").first();
  const box = await row.boundingBox();

  if (box === null) throw new Error("no first row");

  const x = box.x + box.width / 2;
  const y = box.y + box.height / 2;
  const under = () => page.evaluate(({ left, top }) => document.elementFromPoint(left, top)?.closest(".reports-row")?.getAttribute("data-draft") ?? null, { left: x, top: y });
  const before = await under();

  await page.locator(".reports-row").nth(0).getByRole("checkbox").click();
  const one = await under();

  await page.locator(".reports-row").nth(1).getByRole("checkbox").click();
  const two = await under();

  expect(one).toBe(before);
  expect(two).toBe(before);
}, 60_000);
