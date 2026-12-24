import { agentBrowserExecutable } from "../testing/chromePage";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, beforeAll, expect, it } from "vitest";
import { appServer, type AppServer } from "../testing/appServer";

const exec = promisify(execFile);

const profile = mkdtempSync(join(tmpdir(), "gt4c-"));

const session = `gt4c-${process.pid}`;

let server: AppServer;

let origin: string;

const browser = async (...args: string[]) => (await exec(agentBrowserExecutable, ["--session", session, "--json", ...args], { maxBuffer: 8 * 1024 * 1024, timeout: 25_000 })).stdout;

const read = async <T,>(expression: string): Promise<T> => {
  // SAFETY: the envelope is agent-browser's result for the constant expressions below.
  const reply = JSON.parse(await browser("eval", expression)) as { success: boolean; data: { result: T }; error?: string };

  if (!reply.success) throw new Error(reply.error);

  return reply.data.result;
};

const wait = async (expression: string) => browser("wait", "--fn", expression);

beforeAll(async () => {
  server = await appServer();
  origin = server.resolvedUrls.local[0] ?? "";
  await browser("--profile", profile, "open", new URL("/harness.html?view=workstreams&tabs=1&seed=bubbles", origin).href);
}, 90_000);

afterAll(async () => {
  try { await browser("close"); } finally { await server?.close(); rmSync(profile, { recursive: true, force: true }); }
});

it("gt4c_find_larger_and_reset_act_from_a_focused_xterm_terminal", async () => {
  await wait(`!!window.__fake && !!document.querySelector('.rail-row')`);
  await browser("click", ".rail-row");
  await wait(`!!document.querySelector('.pane-screen')`);
  await browser("click", ".terminal-new");
  await wait(`!!document.querySelector(".bubble .xterm-screen")`);
  await read(`document.querySelector('.bubble:not([hidden]) .xterm-helper-textarea').focus()`);
  const writes = `window.__fake.app.calls.filter(c => c.method === 'terminal.write').length`;
  await read(`window.__writes = ${writes}`);
  const stored = `(JSON.parse(localStorage.getItem('roundup:app-settings') ?? '{}').fontSize ?? 'default')`;

  await browser("press", "Alt+Meta+f");
  await wait(`document.activeElement === document.querySelector('input[aria-label="Find in Terminal"]')`);
  await browser("press", "Escape");
  await wait(`!document.querySelector('input[aria-label="Find in Terminal"]')`);

  for (let press = 0; press < 3; press++) await browser("press", "Meta+=");
  await wait(`${stored} !== 'default'`);
  const grown = await read<number>(stored);
  await browser("press", "Meta+0");
  await wait(`${stored} === 'default'`);
  expect(grown).toBeGreaterThan(13);
  expect(await read(`${writes} - window.__writes`)).toBe(0);
}, 120_000);
