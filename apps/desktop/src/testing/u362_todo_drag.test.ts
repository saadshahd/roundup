import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { chromePath, openPage } from "./chromePage";
import type { ChromePage } from "./chromePage";

const found = chromePath();

const run = found || process.env.CI ? describe : describe.skip;

let page: ChromePage;

beforeAll(async () => {
  if (!found) throw new Error("U362 needs Chromium");
  page = await openPage(found);
}, 90_000);

afterAll(async () => { await page?.close(); });

type Checks = Record<string, {status: string; value: unknown}>;

const setup = async (worst = false, origin = "", width = 1280, height = 820) => {
  await page.load(`${origin}/harness.html?view=workstreams&items=1&seed=tree-40${worst ? '&todos=worst' : ''}`, width, height);
  await page.until(`() => Boolean(document.querySelector('.shelf-tabs [role=tab]')) && Boolean(document.querySelector('.rail-row[data-branch][aria-expanded]')) && Boolean(window.__fake)`);
  await page.call(`() => {
    const tab = document.querySelector('#shelf-tab-todos');
    if (tab.getAttribute('aria-expanded') !== 'true') tab.click();
  }`);
  await page.until(`() => Boolean(document.querySelector('.shelf .todo-row, .shelf [data-fold]'))`);
  await page.until(`() => !document.querySelector('.rail-row[data-selected]')`);
  await page.call(`() => document.querySelector('.shelf [data-fold][aria-controls="todos-to-come"][aria-expanded="false"]')?.click()`);
  await page.until(`() => Boolean(document.querySelector('.shelf .todo-row-button'))`);
};

run('u137 compound selected ground', () => {
  for (const [coverage, scheme, width] of [
    ['full', 'light', 1280],
  ] as const) {
    it(`u137_compound_ground_never_silently_ignores_${coverage}_coverage ${scheme} ${width}`, async () => {
      await page.scheme(scheme);
      await setup(false, '', width, 800);
      await page.call(`(coverage, scheme) => {
        document.body.innerHTML = '<div class="compound"><button><span>Nested Rail label</span></button></div>';
        const sheet = document.head.appendChild(document.createElement('style'));
        sheet.textContent = 'body {background: white} .compound {width: 200px; height: 32px; padding-left: 24px; background-color: white; background-image: linear-gradient(rgb(0, 0, 0), rgb(0, 0, 0)), linear-gradient(rgba(0, 0, 0, .1), rgba(0, 0, 0, .1)); background-size: 2px 100%, auto; background-repeat: no-repeat; background-position: left top} .compound button {background: transparent; color: rgb(112, 112, 112)}';
        if (scheme === 'dark') {
          document.body.style.backgroundColor = 'black';
          document.querySelector('.compound').style.backgroundColor = 'black';
          document.querySelector('.compound').style.backgroundImage = 'linear-gradient(rgb(255, 255, 255), rgb(255, 255, 255)), linear-gradient(rgba(255, 255, 255, .4), rgba(255, 255, 255, .4))';
          document.querySelector('.compound button').style.color = 'rgb(170, 170, 170)';
        }
        if (coverage === 'single') {
          document.querySelector('.compound').style.backgroundImage = 'linear-gradient(rgba(0, 0, 0, .1), rgba(0, 0, 0, .1))';
          document.querySelector('.compound').style.backgroundSize = 'auto';
        }
        if (coverage === 'padded') {
          document.querySelector('.compound').textContent = 'Padded Rail label';
          document.querySelector('.compound').style.color = 'rgb(112, 112, 112)';
        }
        if (coverage === 'partial') document.querySelector('.compound').style.backgroundSize = '2px 100%, 50% 100%';
        if (coverage === 'overlapping') document.querySelector('.compound').style.backgroundSize = '100% 100%, auto';
      }`, coverage, scheme);
      const checks = await page.call<Checks>(`() => window.__checks()`);
      expect(checks.D5?.status).toBe('fail');
      expect(checks.D10?.status).toBe('fail');
      expect(checks.D10?.value).toEqual(expect.objectContaining({failing: expect.arrayContaining(['D5'])}));

      expect(checks.D5?.value).toEqual({text: expect.closeTo(3.949511, 5)});
    }, 30_000);
  }
});
