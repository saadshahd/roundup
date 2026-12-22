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

type Point = {x: number; y: number};

type Checks = Record<string, {status: string; value: unknown}>;

const setup = async (worst = false, origin = "", width = 1280, height = 820) => {
  await page.load(`${origin}/harness.html?view=workstreams&items=1&seed=tree-40${worst ? '&todos=worst' : ''}`, width, height);
  await page.until(`() => Boolean(document.querySelector('.shelf-tabs [role=tab]')) && Boolean(document.querySelector('.rail-row[data-branch][aria-expanded]')) && Boolean(window.__fake)`);
  await page.call(`() => {
    const tab = document.querySelector('#shelf-tab-todos');
    if (tab.getAttribute('aria-expanded') !== 'true') tab.click();
  }`);
  await page.until(`() => Boolean(document.querySelector('.shelf [data-shelf-group="unassigned"] .shelf-group-control'))`);
  await page.until(`() => !document.querySelector('.rail-row[data-selected]')`);
  await page.call(`() => document.querySelector('.shelf [data-shelf-group="unassigned"] .shelf-group-control')?.click()`);
  await page.until(`() => Boolean(document.querySelector('.shelf .todo-row-button'))`);
};

const point = (selector: string) => page.call<Point>(`selector => {
  const el = document.querySelector(selector);
  el.scrollIntoView({block: 'nearest'});
  const b = el.getBoundingClientRect();
  return {x: b.left + b.width / 2, y: b.top + b.height / 2};
}`, selector);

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

      // WCAG: #707070 on RGB(229.5,229.5,229.5). The leading mark is outside the label.
      expect(checks.D5?.value).toEqual({text: expect.closeTo(3.949511, 5)});
    }, 30_000);
  }
});

run('u362 rendered Todo drag', () => {
  // The drop target and calls do not change with scheme; the wash reads its own Token.
  for (const scheme of ['light'] as const) {
    it(`u362_a_drop_moves_to_the_workstream ${scheme}`, async () => {
      await page.scheme(scheme);
      await setup();
      const id = await page.call<string>(`() => document.querySelector('.shelf .todo-row').dataset.todo`);
      const home = await page.call<string>(`() => document.querySelector('.rail-row[data-branch][aria-expanded]').dataset.id`);
      const from = await point(`.shelf [data-todo="${id}"] .todo-row-button`);
      const to = await point('.rail-row[data-branch][aria-expanded]');
      await page.pointer('down', from.x, from.y);
      await page.pointer('move', to.x, to.y);
      expect(await page.call<string>(`() => document.querySelector('[data-todo-drop]')?.dataset.id`)).toBe(home);

      await page.pointer('up', to.x, to.y);
      await page.until(`() => window.__fake.app.calls.some(c => c.method === 'todo.move')`);
      expect(await page.call(`() => window.__fake.app.calls.filter(c => c.method === 'todo.move').at(-1).params`)).toEqual({id: Number(id), home});
      expect(await page.call(`() => window.__fake.app.calls.filter(c => c.method === 'todo.reorder').length`)).toBe(0);
      const movedHome = await page.call<string>(`async id => (await window.__fake.app.rpc('todo.list', {})).find(todo => todo.id === Number(id)).home`, id);
      expect(movedHome).toBe(home);
    }, 60_000);
  }
});

run('u362 rendered Todo drag that moves nothing', () => {
  it('u362_a_drop_elsewhere_escape_or_on_an_agent_calls_nothing', async () => {
    await page.scheme('light');
    await setup();
    const id = await page.call<string>(`() => document.querySelector('.shelf .todo-row').dataset.todo`);
    const from = await point(`.shelf [data-todo="${id}"] .todo-row-button`);
    const home = await point('.rail-row[data-branch][aria-expanded]');
    const elsewhere = await point('.shelf-head');
    const calls = () => page.call<string[]>(`() => window.__fake.app.calls.filter(c => c.method === 'todo.move' || c.method === 'todo.reorder').map(c => c.method)`);

    await page.pointer('down', from.x, from.y);
    await page.pointer('move', home.x, home.y);
    expect(await page.call(`() => Boolean(document.querySelector('[data-todo-drop]'))`)).toBe(true);
    await page.press('Escape', 'Escape');
    await page.pointer('up', home.x, home.y);
    expect(await page.call(`() => document.querySelector('[data-todo-drop]')`)).toBeNull();
    await page.pointer('down', from.x, from.y);
    await page.pointer('move', home.x, home.y);
    await page.pointer('move', elsewhere.x + 10, elsewhere.y);
    expect(await page.call(`() => document.querySelector('[data-todo-drop]')`)).toBeNull();
    await page.pointer('up', elsewhere.x + 10, elsewhere.y);
    const agent = await point('.rail-row:not([data-branch])');
    await page.pointer('down', from.x, from.y);
    await page.pointer('move', agent.x, agent.y);
    expect(await page.call(`() => document.querySelector('[data-todo-drop]')`)).toBeNull();
    await page.pointer('up', agent.x, agent.y);
    await new Promise((resolve) => setTimeout(resolve, 300));
    expect(await calls()).toEqual([]);
  }, 60_000);
});

run('u362 rendered move failure', () => {
  for (const scheme of ['light'] as const) {
    it(`u362_a_failed_move_stays_visible_on_the_densest_seed ${scheme}`, async () => {
      await page.scheme(scheme);
      await setup(true);
      // Seed the full list while closed, then mount it once; 200 acknowledged creates need no intermediate layout.
      await page.call(`() => document.querySelector('#shelf-tab-todos').click()`);
      await page.until(`() => Boolean(document.querySelector('.shelf[hidden]')) && !document.querySelector('.shelf .todo-row')`);
      await page.call(`() => document.querySelector('[aria-label="Todo fixture"] button').click()`);
      await page.until(`() => document.querySelector('[aria-label="Todo fixture"] button').getAttribute('aria-pressed') === 'true'`);
      await page.press('k', 'KeyK', 4);
      await page.press('b', 'KeyB');
      await page.until(`() => document.querySelectorAll('.shelf .todo-row').length === 200`);
      await page.call(`() => document.querySelector('.shelf [data-shelf-group="unassigned"] .shelf-group-control[aria-expanded="false"]')?.click()`);
      await page.until(`() => document.querySelector('.shelf .todo-row-button').getBoundingClientRect().width > 0`);
      await page.call(`() => { document.querySelector('.shelf').style.width = '163px'; }`);
      await page.call(`async () => {
        await document.fonts.ready;
        await Promise.all([...document.querySelectorAll('.columns, .shelf, .shelf .todo-row')].flatMap(row => row.getAnimations()).map(animation => animation.finished));
      }`);
      const id = await page.call<string>(`() => document.querySelector('.shelf .todo-row').dataset.todo`);
      const from = await point('.shelf .todo-row-button');
      const to = await point('.rail-row[data-branch][aria-expanded]');
      await page.pointer('down', from.x, from.y);
      await page.pointer('move', to.x, to.y);
      expect(await page.call(`() => Boolean(document.querySelector('[data-todo-drop]'))`)).toBe(true);
      await page.call(`() => window.__fake.failNext(-32003, 'Cannot move this Todo', 'todo.move')`);
      await page.pointer('up', to.x, to.y);
      await page.until(`() => document.querySelector('.app-toast [role="alert"]')?.textContent.includes('Cannot move this Todo')`);
      await page.call(`async () => {
        await Promise.all([...document.querySelectorAll('.shelf .todo-row')].flatMap(row => row.getAnimations()).map(animation => animation.finished));
      }`);
      expect(await page.call<boolean>(`id => {
        const row = document.querySelector('.shelf [data-todo="' + id + '"]');
        return row?.checkVisibility() && document.querySelector('.app-toast [role="alert"]')?.textContent.includes('Cannot move this Todo');
      }`, id)).toBe(true);
    }, 30_000);
  }
});
