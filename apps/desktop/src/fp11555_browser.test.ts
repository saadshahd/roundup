import { afterAll, beforeAll, expect, it } from "vitest";
import { chromePath, openPage } from "./testing/chromePage";
import type { ChromePage } from "./testing/chromePage";

const counting = `
  window.__frames = { callbacks: 0, points: 0 };
  const request = window.requestAnimationFrame.bind(window);
  window.requestAnimationFrame = callback => request(time => { window.__frames.callbacks++; callback(time); });
  const point = document.elementFromPoint.bind(document);
  document.elementFromPoint = (x, y) => { window.__frames.points++; return point(x, y); };
`;

let page: ChromePage;

const frames = () => page.call<{ callbacks: number; points: number }>(`() => ({ ...window.__frames })`);

const quiet = (ms: number) => page.call<void>(`(ms) => new Promise(resolve => setTimeout(resolve, ms))`, ms);

beforeAll(async () => {
  const chrome = chromePath();

  if (!chrome) throw new Error("FP11555 requires Chromium");
  page = await openPage(chrome, { beforeLoad: counting });
  await page.load("/harness.html?view=workstreams&items=1&tabs=1&seed=agents-10&renderer=webgl&rest=1");
  await page.until(`() => Boolean(document.querySelectorAll('.rail-row').length >= 10 && document.querySelector('.terminal-new'))`);
  await page.call(`() => document.querySelector('.terminal-new').click()`);
  await page.until(`() => Boolean(document.querySelector('.xterm canvas'))`);
}, 90_000);

afterAll(async () => { await page?.close(); });

it("fp11555b_an_idle_app_runs_no_animation_frame_callback", async () => {
  await page.call(`() => { let n = 0; const tick = () => { if (++n < 10) requestAnimationFrame(tick); }; requestAnimationFrame(tick); }`);
  await quiet(500);
  const moving = await frames();

  expect(moving.callbacks).toBeGreaterThanOrEqual(10);

  await quiet(1000);
  const before = await frames();

  await quiet(2000);
  expect(await frames()).toEqual(before);
  expect((await frames()).points).toBe(0);

  await page.call(`() => document.body.append(document.createElement('div'))`);
  await quiet(500);
  const changed = await frames();

  expect(changed.callbacks).toBeGreaterThan(before.callbacks);

  await quiet(1000);
  expect(await frames()).toEqual(changed);
}, 60_000);
