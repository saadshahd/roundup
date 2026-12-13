import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, it } from "vitest";
import { shelfBrowser } from "../shelf/u371Browser";
import { captureDir } from "../testing/captures";
import { openPadsSearch } from "../testing/padsSearch";
import type { Checks } from "../testing/checks";
import { editWalk } from "./editWalkBrowser";

const { rig, browser, evaluate, settle, openShelf } = shelfBrowser();

const title = "Review findings ".repeat(13).slice(0, 200);

const source = 'before **word** after\n\n<mark><span data-pad-color="blue">Existing finding</span></mark>\n\n' + Array.from({ length: 80 }, (_, i) => `Review paragraph ${i + 1}. Keep the recorded evidence and the next action together.\n\n`).join("");

const triggerSelector = 'button[aria-label="Text colour"]';

it("u5808b_colour_palette_capture", { retry: 0, timeout: 180000 }, async () => {
  const directories = ["U5808a", "U5808b"].flatMap(id => {
    const dir = captureDir(id);

    return dir ? [join(dir, process.env.ROUNDUP_CAPTURE_PHASE ?? "head")] : [];
  });

  for (const dir of directories) mkdirSync(dir, { recursive: true });
  await openShelf("tree-40", 288, 320, 1512, "dark");
  await browser("set", "viewport", "1512", "950");

  if (directories[0]) {
    await browser("record", "start", join(directories[0], "interactions.webm"));
    await browser("open", `${rig.server.resolvedUrls.local[0]}harness.html?view=workstreams&items=1&tabs=1&seed=tree-40`);
    await browser("wait", ".shelf-tabs");
  }

  await browser("set", "media", "dark");
  await browser("wait", "--fn", "innerWidth === 1512 && innerHeight === 950 && matchMedia('(prefers-color-scheme: dark)').matches");
  await evaluate(`(async () => { await window.__fake.app.rpc('pad.create', ${JSON.stringify({ name: title, text: source })}); document.querySelector('#shelf-tab-pads').click(); return true; })()`);
  await browser("wait", ".pads-count-line");
  await evaluate(openPadsSearch);
  await browser("wait", ".pad-name");
  await evaluate(`(() => { [...document.querySelectorAll('.pad-name')].find(row => row.textContent === ${JSON.stringify(title)}).focus(); return true; })()`);
  await browser("press", "Enter");
  await editWalk(browser);
  await settle();
  await browser("wait", 'button[aria-label="Text colour"]');
  await browser("click", ".pad-centre .ProseMirror");
  await evaluate(`(() => { const text = document.querySelector('.pad-centre .ProseMirror strong').firstChild; window.getSelection().setBaseAndExtent(text, 0, text, 4); return true; })()`);
  await browser("wait", "--fn", "window.getSelection().toString() === 'word'");
  await evaluate(`window.__colourTrigger = document.querySelector('${triggerSelector}'); true`);

  const opening = async (name: string, input: string) => {
    if (input === "pointer") await browser("click", triggerSelector);
    else { await browser("focus", triggerSelector); await browser("press", input); }

    await browser("wait", "--fn", `(() => { const menu = document.querySelector('.pad-colour-menu'); return menu?.hasAttribute('data-open') && menu.dataset.side && getComputedStyle(menu).getPropertyValue('--transform-origin') && getComputedStyle(menu).opacity === '1' && !menu.getAnimations().some(a => a.playState === 'running'); })()`);

    const reading = await evaluate<{ checks: Checks }>(`(() => {
      const trigger = document.querySelector('${triggerSelector}');
      const menu = document.querySelector('.pad-colour-menu');
      const style = getComputedStyle(menu);
      const body = document.querySelector('.pad-centre .pad-editor');
      return { checks: window.__checks(), triggerId: trigger.id, labelledby: menu.getAttribute('aria-labelledby'), controls: trigger.getAttribute('aria-controls'), menuId: menu.id, sameTrigger: trigger === window.__colourTrigger, trigger: trigger.getBoundingClientRect().toJSON(), menu: menu.getBoundingClientRect().toJSON(), placement: menu.dataset.side + '-' + menu.dataset.align, effectiveOffset: menu.getBoundingClientRect().top - trigger.getBoundingClientRect().bottom, offsetSource: "measured: the menu's top edge minus the trigger's bottom edge", transformOrigin: style.getPropertyValue('--transform-origin'), transform: style.transform, menuStyle: menu.getAttribute('style'), scroll: { top: body.scrollTop, height: body.clientHeight, total: body.scrollHeight }, recovery: document.querySelector('.app-toast [role=alert]')?.textContent ?? null };
    })()`);

    for (const dir of directories) {
      await browser("screenshot", join(dir, `${name}.png`));
      writeFileSync(join(dir, `${name}.checks.json`), JSON.stringify({ ...reading.checks, observation: { ...reading, checks: undefined } }, null, 2));
    }

    await browser("press", "Escape");
    await browser("wait", "--fn", `document.activeElement === window.__colourTrigger && document.querySelector('${triggerSelector}').getAttribute('aria-expanded') === 'false' && !document.querySelector('.pad-colour-menu')`);
  };

  for (const [name, input] of [["keyboard", "Enter"], ["reopen", "Enter"], ["space", "Space"], ["pointer", "pointer"]]) await opening(name!, input!);
  await evaluate(`(() => { const body = document.querySelector('.pad-centre .pad-editor'); body.scrollTop = body.clientHeight; return true; })()`);
  await settle();
  await opening("scrolled-keyboard", "Enter");
  await opening("scrolled-pointer", "pointer");
  expect(await evaluate("window.__fake.app.calls.filter(call => call.method === 'pad.write').length")).toBe(0);

  await evaluate("document.querySelector('.pad-centre .pad-editor').scrollTop = 0; true");
  await settle();
  await browser("click", ".pad-centre .ProseMirror p:nth-of-type(3)");
  await browser("press", "Home");
  await evaluate("window.__fake.failNext(-32000, 'Pad save rejected: disk is full. Free space and retry.', 'pad.write'); true");
  await browser("keyboard", "type", "Retained review draft ");
  await browser("click", ".pad-head-name");
  await browser("wait", "--fn", "document.querySelector('.app-toast [role=alert]')?.textContent.includes('Free space and retry.')");
  await evaluate("document.querySelector('.pad-centre .pad-editor').scrollTop = 0; true");
  await settle();
  const writes = await evaluate("window.__fake.app.calls.filter(call => call.method === 'pad.write').length");
  await opening("rejected-save", "Enter");
  expect(await evaluate("window.__fake.app.calls.filter(call => call.method === 'pad.write').length")).toBe(writes);

  for (const dir of directories) writeFileSync(join(dir, "fixture.json"), JSON.stringify({ appSha: process.env.ROUNDUP_CAPTURE_SHA ?? execFileSync("git", ["rev-parse", "HEAD"], { encoding: "utf8" }).trim(), observerHash: createHash("sha256").update(readFileSync(new URL(import.meta.url))).digest("hex"), seed: "tree-40", viewport: [1512, 950], scheme: "dark", title, source }));

  if (directories[0]) {
    await browser("record", "stop");

    for (const dir of directories.slice(1)) copyFileSync(join(directories[0], "interactions.webm"), join(dir, "interactions.webm"));
  }
});
