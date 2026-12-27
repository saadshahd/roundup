import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { afterAll, beforeAll, expect, it } from "vitest";
import { chromePath, openPage, FULLSCREEN } from "../testing/chromePage";
import type { ChromePage } from "../testing/chromePage";
import { captureDir } from "../testing/captures";

let page: ChromePage;

beforeAll(async () => {
  const chrome = chromePath();

  if (!chrome) throw new Error("U469 requires Chromium");
  page = await openPage(chrome);
}, 90_000);

afterAll(async () => { await page?.close(); });

const geometry = `() => {
  return {focused:document.activeElement?.outerHTML, shown:[...document.querySelectorAll('.bubble:not([hidden])')].map(e => e.dataset.bubble),
    calls:window.__fake.app.calls.filter(c => ['terminal.open','terminal.close'].includes(c.method)), checks:window.__checks()};
}`;

const capture = async (name: string): Promise<void> => {
  const dir = captureDir("U469");

  if (!dir) return;
  const observed = await page.call<{ checks: Record<string, { status: string }> }>(geometry);

  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, `${name}.png`), Buffer.from(await page.shot(), "base64"));
  writeFileSync(join(dir, `${name}.checks.json`), JSON.stringify(observed.checks));
  writeFileSync(join(dir, `${name}.geometry.json`), JSON.stringify(observed));
  const baseline = process.env["ROUNDUP_U469_BASELINE"];

  if (baseline && name === "bar-1280-light") writeFileSync(join(dir, "main-observer.json"), JSON.stringify(JSON.parse(readFileSync(baseline, "utf8"))));
};

const KEYS = [["Enter", "Enter"], [" ", "Space"]] as const;

it.each(["empty-project", "bubbles"])("u469_every_tab_close_and_plus_is_named_and_keyboard_reachable: %s", async seed => {
  await page.load(`/harness.html?seed=${seed}`);
  await page.until(`() => Boolean(window.__fake && document.querySelector('.terminal-new'))`);

  if (seed === "bubbles") {
    await page.call(`() => document.querySelector('[data-id="runner"]').click()`);
    await page.until(`() => document.querySelectorAll('.terminal-tab').length === 3`);
  }

  const names = await page.call<string[]>(`() => [...document.querySelectorAll('.terminal-tabs button')].map(e=>e.getAttribute('aria-label') ?? e.textContent)`);
  expect(names.every(Boolean)).toBe(true);
  expect(await page.call(`() => document.querySelectorAll('.terminal-tabs button[aria-label="New Terminal"]').length`)).toBe(1);
  await page.call(`() => document.querySelector('.terminal-tabs button').focus()`);

  for (const name of names) {
    expect(await page.call(`() => document.activeElement.getAttribute('aria-label') ?? document.activeElement.textContent`)).toBe(name);

    if (name !== "New Terminal") await page.press('Tab','Tab');
  }

  expect(await page.call(`() => document.querySelector('.terminal-tabs button button')`)).toBeNull();

  for (const [key, code] of KEYS) {
    await page.call(`() => document.querySelector('.terminal-new').focus()`);
    const before = await page.call<number>(`() => window.__fake.app.calls.filter(c => c.method === 'terminal.open').length`);
    await page.press(key, code);
    await page.until(`() => window.__fake.app.calls.filter(c => c.method === 'terminal.open').length === ${before + 1} && document.querySelector('.bubble:not([hidden]) .xterm-helper-textarea') === document.activeElement`);
  }

  if (seed !== "bubbles") return;

  for (const [[key, code], tab] of [[KEYS[0], "101"], [KEYS[1], "102"]] as const) {
    await page.call(`() => document.querySelector('.terminal-tab[data-bubble="${tab}"]').focus()`);
    await page.press(key, code);
    await page.until(`() => document.querySelector('.terminal-tab[data-bubble="${tab}"]').getAttribute('aria-pressed')==='true'`);
    expect(await page.call(`() => [...document.querySelectorAll('.bubble:not([hidden])')].map(e=>e.dataset.bubble)`), `${code} on tab ${tab} shows its Bubble`).toEqual([tab]);
  }
}, 60_000);

it.skipIf(!captureDir("U469"))("u469_the_observer_records_open_switch_minimise_pull_close_failure_and_selection", async () => {
  for (const scheme of ['light', 'dark'] as const) {
    await page.scheme(scheme);

    for (const width of [FULLSCREEN.width]) {
      await page.load('/harness.html?view=workstreams&items=1&tabs=1&seed=bubbles', width, FULLSCREEN.height);
      await page.until(`() => Boolean(window.__fake && document.querySelector('[data-id="runner"]'))`);
      await page.call(`() => { document.querySelector('#shelf-tab-todos')?.click(); document.querySelector('[data-id="runner"]').click(); }`);
      await page.until(`() => document.querySelectorAll('.terminal-tab').length===3`);

      const record = async (state: string): Promise<void> => {
        await capture(`journey-${width}-${scheme}-${state}`);
      };

      await record('selected');
      await page.call(`() => document.querySelector('.terminal-new').click()`);
      await page.until(`() => document.querySelectorAll('.terminal-tab').length===4`);
      await record('opened');
      await page.call(`() => document.querySelector('.terminal-tab[data-bubble="101"]').click()`);
      await record('switched');
      await page.call(`() => document.querySelector('.terminal-tab[data-bubble="101"]').click()`);
      await record('minimised');
      await page.call(`() => document.querySelector('.terminal-tab[data-bubble="102"]').click()`);
      await record('restored');
      await page.call(`() => {
        window.dispatchEvent(new PointerEvent('pointerdown',{pointerType:'mouse',button:2,buttons:2,clientX:500,clientY:300}));
        window.dispatchEvent(new PointerEvent('pointermove',{pointerType:'mouse',button:-1,buttons:2,clientX:520,clientY:300}));
        window.dispatchEvent(new PointerEvent('pointerup',{pointerType:'mouse',button:2,buttons:0,clientX:520,clientY:300}));
      }`);
      await record('pulled');
      await page.call(`() => document.querySelector('.terminal-tab-pair[data-bubble="101"] button:last-of-type').click()`);
      await page.until(`() => Boolean(window.__fake.app.answerQuestion)`);
      await page.call(`() => window.__fake.app.answerQuestion(true)`);
      await page.until(`() => document.querySelectorAll('.terminal-tab').length===3`);
      await record('closed');
      await page.call(`() => {
        window.__fake.app.handlers['terminal.close']=()=>{throw new Error('cannot close this Terminal');};
        document.querySelector('.terminal-tab-pair button:last-of-type').click();
      }`);
      await page.call(`() => window.__fake.app.answerQuestion(true)`);
      await page.until(`() => document.querySelector('.app-toast [role="alert"]')`);
      await record('rejected');
      await page.call(`() => document.querySelector('[data-id="dense"]').click()`);
      await page.until(`() => document.querySelectorAll('.terminal-tab').length===10`);
      await record('selection');
      await page.until(`() => document.querySelector('.terminal-new')`);
      await page.call(`() => document.querySelector('.terminal-new').click()`);
      await page.until(`() => document.querySelectorAll('.terminal-tab').length>=1`);
      await record('missing-selection');
    }
  }
}, 60_000);
