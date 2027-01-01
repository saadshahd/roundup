import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { afterAll, beforeAll, expect, it } from "vitest";
import { captureDir } from "../testing/captures";
import { chromePath, FULLSCREEN, openPage } from "../testing/chromePage";
import type { ChromePage } from "../testing/chromePage";

const output = captureDir("hum");

const found = chromePath();

type Wire = Parameters<ChromePage["call"]>[1];

const kept: Wire[] = JSON.parse(readFileSync(resolve(process.cwd(), "../../extensions/hum/test/panels.json"), "utf8"));

let page: ChromePage;

beforeAll(async () => {
  if (output === null) return;

  if (!found) throw new Error("hum capture needs Chromium");

  mkdirSync(output, { recursive: true });
  page = await openPage(found);
}, 90_000);

afterAll(async () => { await page?.close(); });

const show = (panel: Wire, on: boolean) => page.call(`(panel, on) => {
  window.__fake.app.handlers["rail.tree"] = () => [{ id: "ext:/hum", name: "hum", parent: null, order: 0, kind: "extension", state: on ? "running" : "stopped", health: null, panel: true }];
  window.__fake.app.handlers["panel.read"] = () => on ? { dir: "/hum", render: "r" + Math.random(), panel } : { dir: "/hum" };
  window.__fake.app.handlers["action.list"] = () => [];
  const actor = { kind: "user", id: "user", parent: null };
  window.__fake.app.emit({ name: "rail.changed", actor });
  window.__fake.app.emit({ name: "panel.changed", actor, data: { dir: "/hum" } });
}`, panel, on);

const shot = async (name: string) => writeFileSync(join(output ?? "", `${name}.png`), Buffer.from(await page.shot(), "base64"));

const open = async () => {
  await page.scheme("dark");
  await page.load("/harness.html", FULLSCREEN.width, FULLSCREEN.height);
  await page.until(`() => Boolean(window.__fake)`);
};

it.skipIf(output === null)("hu136_capture_states", async () => {
  await open();

  await show(kept[0] ?? null, false);
  await page.call(`() => document.querySelector('.rail-row[data-extension], [data-node="ext:/hum"], .rail-row')?.click()`);
  await page.until(`() => Boolean(document.querySelector('.extension-panel .empty-state-actions'))`);
  await shot("off");

  await show(kept[0] ?? null, true);
  await page.until(`() => Boolean(document.querySelector('.extension-panel .empty-state'))`);
  await shot("empty");

  await show(kept[1] ?? null, true);
  await page.until(`() => document.querySelectorAll('.panel-wait').length > 1`);
  await page.call(`() => document.querySelectorAll('.panel-fold-trigger[data-closed], .panel-fold-trigger[aria-expanded="false"]').forEach(trigger => trigger.click())`);
  await page.until(`() => document.querySelectorAll('.panel-wait').length >= 12`);

  const rows = await page.call<number>(`() => document.querySelectorAll('.panel-wait').length`);

  for (let index = 0; index < rows; index += 1) {
    await page.call(`index => document.querySelectorAll('.panel-wait')[index].click()`, index);
    await page.until(`index => document.querySelectorAll('.panel-wait')[${index}]?.getAttribute('aria-selected') === 'true'`);
    await shot(`state-${String(index).padStart(2, "0")}`);
  }

  expect(rows).toBeGreaterThanOrEqual(12);
}, 180_000);
