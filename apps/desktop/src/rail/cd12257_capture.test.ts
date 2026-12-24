import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { expect, it } from "vitest";
import { captureDir } from "../testing/captures";
import { openLane } from "../todos/laneBrowser";

const selected = captureDir("CD12257f");

const prepare = `(async () => {
  const app = window.__fake.app;
  const user = { kind: 'user', id: 'you', parent: null };

  for (const id of ['tokens', 'logins', 'docs']) {
    const door = (await app.rpc('rail.tree', {})).find(node => node.id === id);
    const status_revision = String(BigInt(door.status_revision ?? '0') + 1n);
    const status = { kind: 'idle', label: 'ready', since: Date.now(), finished: '1' };
    window.__fake.emit({ actor: user, name: 'agent.status', data: { attempt: door.attempt ?? '1', status_revision, id, status } });
  }

  const item = (id, name, reason) => reason ? { kind: 'agent', id, name, reason } : { kind: 'agent', id, name };
  const cleared = [item('tokens', 'token-rotation'), item('logins', 'login-store')];
  const refused = [item('docs', 'docs', 'asking')];
  app.handlers['workstream.clear_finished'] = () => ({ cleared, refused, summary: '', operation: 'op-1' });
  return true;
})()`;

it.skipIf(!selected)("cd12257f_rendered_policy_capture", async () => {
  if (!selected) return;
  const dir = join(dirname(selected), "CD12257");
  mkdirSync(dir, { recursive: true });

  for (const scheme of ["dark", "light"] as const) {
    const lane = await openLane(1512, scheme, "cd12257");

    try {
      const snap = async (step: string) => {
        writeFileSync(join(dir, `${scheme}-${step}.checks.json`), JSON.stringify(await lane.evaluate("window.__checks()")) + "\n");
        await lane.browser("screenshot", join(dir, `${scheme}-${step}.png`));
      };

      await lane.evaluate(prepare);
      await lane.browser("click", '[data-id="auth"] .name');
      await lane.browser("press", "ArrowRight");
      await lane.until("!!document.querySelector('[data-id=docs]')");

      for (const id of ["tokens", "logins", "docs", "auth"]) await lane.browser("click", `[data-id="${id}"] .name`);

      await lane.browser("hover", '[data-id="auth"]');
      await lane.until("!!document.querySelector('[data-id=auth] button[aria-label=\"Clear done\"]')");
      await snap("icon-hover");

      await lane.browser("click", '[data-id="auth"] button[aria-label="Clear done"]');
      await lane.until("!!document.querySelector('.rail-clear-done') && document.querySelectorAll('.rail-clear-done li').length >= 3");
      await lane.until("document.activeElement?.closest('.rail-clear-done') !== null");
      await snap("card-open");
      expect(await lane.evaluate<number>("window.__fake.app.calls.filter(call => call.method === 'workstream.clear_finished').length")).toBe(1);

      await lane.browser("press", "Enter");
      await lane.until("!document.querySelector('.rail-clear-done') && /Cleared 2/.test(document.body.textContent)");
      await snap("toast");
      expect(await lane.evaluate<number>("window.__fake.app.calls.filter(call => call.method === 'workstream.clear_finished').length")).toBe(2);
    } finally {
      await lane.close();
    }
  }
}, 180_000);
