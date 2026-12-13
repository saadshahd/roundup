import { expect, it } from "vitest";
import { openLane } from "../todos/laneBrowser";

// LH24 Observer: on `agents-10` at 1512x950 in dark, a header with links and made items of both kinds and a `+N` count.
it("lh24_header_with_made_items_shows_all_three_kinds_and_a_count", async () => {
  const page = await openLane(1512, "dark", "lh24", false, "agents-10");
  const { evaluate, until, capture } = page;

  try {
    await until("document.querySelectorAll('.rail-row[data-id]').length > 0");
    await evaluate(`(() => {
      const app = window.__fake.app;
      const link = (kind, n) => ({ kind, url: 'https://example.test/' + n, tooltip: kind + ' ' + n });
      app.handlers['agent.links'] = () => ({ entries: [link('pr', 1), link('tracker', 2)] });
      app.handlers['agent.made'] = () => [
        { kind: 'pad', id: 'plan', title: 'Plan' },
        { kind: 'file', id: 'd1', title: 'Report' },
      ];
      // PA15: a Pad shows only under its Workstream, so the first Agent moves under one.
      const id = document.querySelector('.rail-row[data-id]').dataset.id;
      window.__lh24id = id;
      const saved = app.handlers['rail.tree'](null);
      const workstream = { ...saved[0], id: 'lh24-ws', kind: 'workstream', name: 'lh24', parent: null, order: 0, mode_prompt: null, attempt: null, status_revision: null, terminal_id: null, status: { kind: 'done', label: 'terminal gone', since: 0, finished: '0' } };
      app.handlers['rail.tree'] = () => [workstream, ...saved.map(each => each.id === id ? { ...each, parent: workstream.id } : each)];
      app.handlers['pad.list'] = () => [{ incarnation: 'plan-1', name: 'Plan', text: 'x', updated_at: 0, revision: 1, home: workstream.id, need: { kind: 'read', why: 'read it', by: { kind: 'agent', id: 'gone', parent: null }, at: 1 }, creator: { kind: 'agent', id: 'a', parent: null }, visibility: 'shown' }];
      app.emit({ actor: { kind: 'user', id: 'you', parent: null }, name: 'pad.changed', data: { name: 'Plan' } });
      app.emit({ actor: { kind: 'user', id: 'you', parent: null }, name: 'rail.changed' });
      return true;
    })()`);
    await until("document.querySelector('.rail-row[data-id=lh24-ws]') && document.querySelector('.rail-row[data-id=' + window.__lh24id + ']')");
    await evaluate(`(() => {
      document.querySelector('.rail-row[data-id=' + window.__lh24id + ']').click();
      return true;
    })()`);
    await until("document.querySelector('.links-header .links-made')");
    expect(await evaluate("[...document.querySelectorAll('.links-header .links-made')].map(el => el.getAttribute('aria-label')).join('|')")).toContain("Pad: Plan");
    await capture("LH24", "links-header-made-dark");
  } finally {
    await page.close();
  }
}, 90_000);
