import { executable } from "../todos/laneBrowser";
import { execFile } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { promisify } from "node:util";
import { afterAll, beforeAll } from "vitest";
import { appServer } from "../testing/appServer";
import type { AppServer } from "../testing/appServer";

const exec = promisify(execFile);

interface Rig {
  server: AppServer;
}

/**
 * The real App on a Vite server and one agent-browser session, for the Shelf browser tests. Each test file calls it
 * once at its top level (it registers the file's hooks), so the sequencer can give each file to its own shard slot.
 */
export function shelfBrowser(initScript?: string) {
  const profile = mkdtempSync(join(tmpdir(), "u371-browser-"));
  const session = `u371-${basename(profile)}`;

  if (initScript) writeFileSync(join(profile, "init.js"), initScript);
  const browser = async (...args: string[]) => (await exec(executable, ["--session", session, "--profile", profile, ...(initScript ? ["--init-script", join(profile, "init.js")] : []), ...args], { timeout: 60_000 })).stdout;
  const evaluate = async <T,>(script: string): Promise<T> => JSON.parse(await browser("eval", script));
  const rig: Rig = { server: undefined! };

  beforeAll(async () => {
    rig.server = await appServer();
  }, 90_000);

  afterAll(async () => {
    await browser("close");
    await rig.server?.close();
    rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  }, 90_000);

  // ResizeObserver delivers geometry before the next paint; frame.toggle flushes the
  // hidden Shelf before showing it, and Pane refits on the next frame after settling.
  const settle = () => evaluate(`(async () => {
    await new Promise(resolve => requestAnimationFrame(resolve));
    await Promise.all(document.getAnimations().filter(a => a.effect?.target?.matches?.('.shelf, .shelf-scrim, .columns, .drawer')).map(a => a.finished.catch(() => {})));
    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    return true;
  })()`);

  const openShelf = async (seed = "tree-40", rail = 288, shelf = 320, width = 1280, scheme = "light", terminalTabs = true) => {
    await browser("set", "viewport", String(width), "800");
    await browser("set", "media", scheme);
    const url = `${rig.server.resolvedUrls.local[0]}harness.html?view=workstreams&items=1&tabs=${terminalTabs ? 1 : 0}&seed=${seed}`;
    // Seed on the small fixture to avoid mounting and discarding a full App.
    await browser("open", `${rig.server.resolvedUrls.local[0]}src/ui/u498.html`);
    await browser("wait", "[data-fixture=tabs]");
    await evaluate(`(() => { localStorage.clear(); localStorage.setItem('roundup:viewer', JSON.stringify({rail:${rail}, shelf:${shelf}})); return true; })()`);
    await browser("open", url);
    await browser("wait", seed === "first-run" ? ".window" : ".shelf-tabs");
    await settle();
  };

  // `⌘K` then `B` rotates the Bench, so it opens a closed Bench or a peek; an open one closes by its head's Close button.
  const toggle = async () => {
    await evaluate(`(() => {
      if (document.querySelector('.window').dataset.shelf === 'open') document.querySelector('.shelf [aria-label="Close the Bench"]').click();
      else { document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', code: 'KeyK', metaKey: true, bubbles: true })); document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'b', code: 'KeyB', bubbles: true })); }
      return true;
    })()`);
    await settle();
  };

  return { rig, browser, evaluate, settle, openShelf, toggle };
}
