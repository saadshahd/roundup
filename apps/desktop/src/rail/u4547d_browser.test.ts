import { afterAll, beforeAll, it } from "vitest";
import { openLane, type LaneBrowser } from "../todos/laneBrowser";
import { captureDir } from "../testing/captures";

let lane: LaneBrowser;

beforeAll(async () => { lane = await openLane(1512, "dark", "u4547d"); }, 60_000);

afterAll(async () => { await lane?.close(); }, 60_000);

it.skipIf(!captureDir("U4547d"))("u4547d_rendered_restart_and_refusal_keep_the_mode_reachable", async () => {
  await lane.seedTodos([], false, "tree-40");
  await lane.capture("U4547d", "before");

  const id = await lane.evaluate<string>(`(async () => {
    const mode = await window.__fake.app.rpc('agent.createMode', { name: 'Review the current changes and preserve all the work', prompt: '  Review é 🧭\\nKeep exact spacing  ' });
    return mode.id;
  })()`);

  const row = `.rail-row[data-id="${id}"]`;
  await lane.until(`document.querySelector(${JSON.stringify(row)}) !== null`);
  await lane.browser("focus", row);
  await lane.capture("U4547d", "stopped-mode");
  await lane.evaluate(`(async () => {
    const { RpcError } = await import('/src/app/seam.ts');
    const restart = window.__fake.app.handlers['agent.restartMode'];
    let refused = false;
    let started;
    window.__fake.app.handlers['agent.restartMode'] = params => {
      if (!refused) { refused = true; throw new RpcError(-32602, 'Mode Agent could not start. Restore Claude, then retry.'); }
      return started ??= restart(params);
    };
    return true;
  })()`);
  await lane.browser("click", `${row} [aria-label=Restart]`);
  await lane.until("document.querySelector('[role=alert]')?.textContent.includes('Mode Agent could not start')");
  await lane.capture("U4547d", "dense-restart-failure");
  await lane.browser("click", '.rail-command-notice button');
  await lane.until("!document.querySelector('.rail-command-notice [role=alert]')");
  await lane.capture("U4547d", "retry-running");
  await lane.browser("focus", row);
  await lane.browser("press", "r");
  await lane.until("window.__fake.app.calls.filter(call => call.method === 'agent.restartMode').length === 3");
  await lane.until(`document.querySelector(${JSON.stringify(`${row} [aria-label=Restart]`)})?.getAttribute('aria-disabled') !== 'true'`);
  await lane.browser("click", `${row} button[aria-label='Row actions']`);
  await lane.until("window.__fake.app.menuLabels().includes('Restart')");
  await lane.evaluate("window.__fake.app.pickMenu('Restart')");
  await lane.until("window.__fake.app.calls.filter(call => call.method === 'agent.restartMode').length === 4");
}, 60_000);
