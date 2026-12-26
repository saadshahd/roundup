import { agentBrowserExecutable } from "../testing/chromePage";
import { execFile } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { promisify } from "node:util";
import { afterAll, beforeAll, expect, it } from "vitest";
import { appServer } from "../testing/appServer";
import type { AppServer } from "../testing/appServer";

const exec = promisify(execFile);

const profile = mkdtempSync(join(tmpdir(), "u12649-"));

const session = `u12649-${process.pid}`;

let server: AppServer;

let origin: string;

const browser = async (...args: string[]) => (await exec(agentBrowserExecutable, ["--session", session, "--json", ...args], { maxBuffer: 8 * 1024 * 1024, timeout: 30_000 })).stdout;

const read = async <T,>(expression: string): Promise<T> => {
  // SAFETY: agent-browser owns this result envelope; expressions below are constant harness observations.
  const reply = JSON.parse(await browser("eval", expression)) as { success: boolean; data: { result: T }; error?: string };

  if (!reply.success) throw new Error(reply.error);

  return reply.data.result;
};

const wait = async (predicate: string) => { await browser("wait", "--fn", predicate); };

beforeAll(async () => {
  server = await appServer();
  origin = server.resolvedUrls.local[0] ?? "";
  await browser("--profile", profile, "open", new URL("/src/ui/u498.html", origin).href);
  await browser("set", "viewport", "1512", "950");
}, 90_000);

afterAll(async () => {
  try { await browser("close"); } finally { await server?.close(); rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 }); }
}, 60_000);

it("u12649e_a_restart_with_an_ended_first_shell_keeps_input_on_its_own_shell", async () => {
  await browser("open", new URL("/harness.html?view=workstreams&items=1&tabs=1&seed=bubbles", origin).href);
  await wait(`!!window.__fake && !!document.querySelector('[data-id="runner"]')`);
  await read(`document.querySelector('[data-id="runner"]').click()`);
  await wait(`!!document.querySelector('.terminal-tab[data-bubble="103"]')`);
  await read(`(() => {
    const app = window.__fake.app;
    const list = app.handlers['terminal.list'];
    app.handlers['terminal.list'] = () => list().filter(t => t.id !== '101').map(t => t.id === '103' ? { ...t, id: '1' } : t);
    app.emit({ actor: { kind: 'user' }, name: 'terminal.changed' });
  })()`);
  await wait(`!document.querySelector('.terminal-tab[data-bubble="101"]') && !!document.querySelector('.terminal-tab[data-bubble="1"]')`);
  await read(`document.querySelector('button.terminal-tab[data-bubble="1"]').click()`);
  await wait(`!!document.querySelector('.bubble[data-bubble="1"] textarea')`);
  await read(`document.querySelector('.bubble[data-bubble="1"] textarea').focus()`);
  await browser("keyboard", "type", "own");
  await wait(`window.__fake.app.calls.some(c => c.method === 'terminal.write' && c.params.id === '1')`);
  expect(await read(`window.__fake.app.calls.filter(c => c.method === 'terminal.write').map(c => c.params.id).filter((id, i, all) => all.indexOf(id) === i)`)).toEqual(["1"]);
}, 120_000);
