import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { captureDir } from "../testing/captures";
import type { Checks } from "../testing/checks";
import { chromePath, openPage } from "../testing/chromePage";
import type { ChromePage } from "../testing/chromePage";

let page: ChromePage;

beforeAll(async () => {
  const chrome = chromePath();

  if (!chrome) throw new Error("U467 and U468 need isolated headless Chromium: set CHROME_PATH");
  page = await openPage(chrome);
}, 90_000);

afterAll(async () => { await page?.close(); });

const VIEWPORTS = [1280, 1440] as const;

const SCHEMES = ["light", "dark"] as const;

const open = async (width: number, scheme: (typeof SCHEMES)[number]) => {
  await page.scheme(scheme);
  await page.load("/harness.html?view=workstreams&items=1&tabs=1&seed=tree-40", width, 800);
  await page.until(`() => Boolean(window.__fake && document.querySelector('.rail-row'))`);
};

const select = async (id: string) => {
  await page.call(`(id) => document.querySelector('.rail-row[data-id="' + id + '"]').click()`, id);
  await page.until(`() => Boolean(document.querySelector('.pane-screen .xterm-helper-textarea'))`);
  await page.call(`() => document.querySelector('.pane-screen .xterm-helper-textarea').focus()`);
};

const readChecks = (): Promise<Checks> => page.call<Checks>(`() => window.__checks()`);

const record = async (id: string, name: string, checks: Checks) => {
  const dir = captureDir(id);

  if (!dir) return;
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, `${name}.png`), Buffer.from(await page.shot(), "base64"));
  writeFileSync(join(dir, `${name}.checks.json`), JSON.stringify(checks, null, 2));
};

describe("u468 attention keeps focus until activated", () => {
  it("u468_attention_keeps_focus_until_activated", async () => {
    for (const width of VIEWPORTS) {
      for (const scheme of SCHEMES) {
        await open(width, scheme);
        await select("payments");

        const before = await page.call<{ selected: string | null; terminal: string | null }>(`() => ({
          selected: document.querySelector('[role=treeitem][aria-selected=true]')?.dataset.id ?? null,
          terminal: document.activeElement?.closest('[data-terminal]')?.dataset.terminal ?? null,
        })`);

        expect(before.terminal).not.toBeNull();

        await page.call(`() => window.__fake.emit({ actor: { kind: "agent", id: "tokens", parent: null }, name: "agent.status", data: { id: "tokens", attempt: "1", status_revision: "9999", status: { kind: "needs-you", label: "needs you", since: Date.now(), finished: "0" } } })`);
        await page.until(`() => [...document.querySelectorAll('button')].some(each => each.getAttribute('aria-label')?.startsWith('◉ Next:'))`);
        expect(await page.call<number>(`() => document.querySelectorAll('.app-toast').length`)).toBe(0);

        const after = await page.call<{ selected: string | null; terminal: string | null }>(`() => ({
          selected: document.querySelector('[role=treeitem][aria-selected=true]')?.dataset.id ?? null,
          terminal: document.activeElement?.closest('[data-terminal]')?.dataset.terminal ?? null,
        })`);

        expect(after).toEqual(before);

        const checks = await readChecks();

        await record("U468", `attention-${width}-${scheme}`, checks);

        await page.call(`() => [...document.querySelectorAll('button')].find(each => each.getAttribute('aria-label')?.startsWith('◉ Next:')).click()`);
        await page.until(`() => document.querySelector('[role=treeitem][aria-selected=true]')?.dataset.id === 'tokens'`);
      }
    }
  }, 60_000);
});
