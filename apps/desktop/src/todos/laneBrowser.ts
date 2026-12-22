import { agentBrowserExecutable } from "../testing/chromePage";
import { execFile } from "node:child_process";
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { promisify } from "node:util";
import { appServer } from "../testing/appServer";
import { captureDir } from "../testing/captures";
import type { Checks } from "../testing/checks";

const exec = promisify(execFile);

export { agentBrowserExecutable as executable } from "../testing/chromePage";

export type LaneBrowser = {
  browser: (...args: string[]) => Promise<string>;
  evaluate: <T>(script: string) => Promise<T>;
  focused: () => Promise<string>;
  tabTo: (name: string) => Promise<void>;
  until: (predicate: string) => Promise<void>;
  capture: (id: string, step: string) => Promise<void>;
  openAsk: () => Promise<void>;
  seedTodos: (titles: readonly string[], blocked?: boolean, seed?: string) => Promise<void>;
  order: () => Promise<number[]>;
  calls: (method?: string) => Promise<{ method: string; params: { id: number } }[]>;
  resetCalls: () => Promise<void>;
  close: () => Promise<void>;
};

export const openLane = async (width: number, scheme: "light" | "dark", name: string, reduced = false, initialSeed: string | null = "tree-40"): Promise<LaneBrowser> => {
  const profile = mkdtempSync(join(tmpdir(), `${name}-browser-`));
  const server = await appServer();

  const session = `${name}-${process.pid}-${width}-${scheme}`;
  const browser = async (...args: string[]) => (await exec(agentBrowserExecutable, ["--session", session, "--profile", profile, ...args], { timeout: 60_000 })).stdout;
  // SAFETY: agent-browser prints the JSON value of the evaluated expression.
  const evaluate = async <T,>(script: string): Promise<T> => JSON.parse(await browser("eval", script)) as T;
  const until = async (predicate: string) => { await browser("wait", "--fn", predicate); };

  await browser("set", "viewport", String(width), width === 1280 ? "800" : "950");
  await browser("set", "media", scheme, ...(reduced ? ["reduced-motion"] : []));

  const reload = async (seed = "tree-40") => {
    await browser("eval", "localStorage.clear()").catch(() => undefined);
    await browser("open", `${server.resolvedUrls!.local[0]}harness.html?view=workstreams&items=1&tabs=1&seed=${seed}`);
    await browser("wait", ".shelf-tabs");
  };

  if (initialSeed !== null) await reload(initialSeed);

  const focused = () => evaluate<string>("(() => { const el = document.activeElement; const row = el.closest('.todo-row'); return `${el.getAttribute('aria-label') ?? el.textContent.trim()}${row?.dataset.id ? '@' + row.dataset.id : ''}`; })()");

  const tabTo = async (name: string) => {
    for (let step = 0; step < 24 && (await focused()) !== name; step++) await browser("press", "Tab");

    if ((await focused()) !== name) throw new Error(`Tab never reached ${name}; focus is on ${await focused()}`);
  };

  const calls = (method?: string) => evaluate<{ method: string; params: { id: number } }[]>(`window.__fake.app.calls.filter(call => ${method === undefined ? "true" : `call.method === ${JSON.stringify(method)}`}).map(call => ({ method: call.method, params: call.params }))`);

  const resetCalls = async () => { await evaluate("(() => { window.__fake.app.calls.length = 0; return true; })()"); };

  const openAsk = async () => {
    for (let attempt = 0; attempt < 8; attempt++) {
      if (await evaluate<boolean>("!!document.querySelector('.ask-input')")) return;
      await browser("press", "Meta+/");
      await new Promise((resolve) => setTimeout(resolve, 250));
    }

    await until("!!document.querySelector('.ask-input')");
  };

  return {
    browser, evaluate, until, calls, resetCalls, focused, tabTo, openAsk,
    capture: async (id, step) => {
      const dir = captureDir(id);

      if (!dir) return;
      mkdirSync(dir, { recursive: true });
      writeFileSync(join(dir, `${width}x${width === 1280 ? 800 : 950}-${scheme}-${step}.checks.json`), JSON.stringify(await evaluate<Checks>("window.__checks()")) + "\n");
      await browser("screenshot", join(dir, `${width}x${width === 1280 ? 800 : 950}-${scheme}-${step}.png`));
    },
    seedTodos: async (titles, blocked = true, seed = "tree-40") => {
      await reload(seed);

      if (seed === "tabs-8") {
        await until("document.querySelectorAll('.project-tab').length === 8 && !document.querySelector('.project-tab [aria-busy=true]')");
        await browser("focus", ".project-tab[data-path=\"/Users/you/project-number-2\"] [role=tab]");
        await browser("press", "Enter");
        await until("document.querySelector('.project-tab[data-path=\"/Users/you/project-number-2\"] [role=tab]').getAttribute('aria-selected') === 'true'");
      }


      if (seed === "conflict") await evaluate("window.__fake.app.rpc('todo.list', null).catch(error => { if (error.code !== -32003) throw error; return []; })");
      await evaluate(`(async () => {
        const rpc = window.__fake.app.rpc;
        const ids = (await rpc('todo.list', null)).map(todo => todo.id);
        if (ids.length) await rpc('todo.delete', { operation: crypto.randomUUID(), ids });
        window.__fake.actAs({ kind: 'agent', id: 'tokens', parent: null });
        const made = [];
        for (const title of ${JSON.stringify(titles)}) made.push(await rpc('todo.create', { title, body: null, blockers: null }));
        if (${blocked}) await rpc('todo.setBlockers', { id: made[2].id, blockers: [made[0].id] });
        window.__fake.actAs({ kind: 'user', id: 'you', parent: null });
        const tab = document.querySelector('#shelf-tab-todos');
        if (tab.getAttribute('aria-expanded') !== 'true') tab.click();
        return true;
      })()`);
      await until("(() => { document.querySelector('.shelf [data-shelf-group=\"unassigned\"] .shelf-group-control[aria-expanded=\"false\"]')?.click(); return document.querySelectorAll('.shelf .todo-row').length >= " + titles.length + "; })()");
      await resetCalls();
    },
    order: () => evaluate<number[]>("[...document.querySelectorAll('.shelf .todo-row[data-id]')].map(row => Number(row.dataset.id))"),
    close: async () => {
      try { await browser("close"); } finally { await server.close(); rmSync(profile, { recursive: true, force: true }); }
    },
  };
};
