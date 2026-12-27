import { agentBrowserExecutable } from "../testing/chromePage";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, it } from "vitest";
import { appServer } from "../testing/appServer";
import { captureDir } from "../testing/captures";

const exec = promisify(execFile);

it("u2572b_a_real_action_choice_reports_creation_failure_without_writing_to_a_Terminal", async () => {
  const captures = captureDir("U2572d");
  const spacingCaptures = captureDir("U4681");
  const userActionCaptures = captureDir("UA13");
  const server = await appServer();
  const origin = server.resolvedUrls.local[0]!;

  try {
    const ready = await fetch(new URL("/__roundup_ready", origin));

    if (!ready.ok) throw new Error(await ready.text());

    for (const theme of spacingCaptures || userActionCaptures ? ["dark"] : captures ? ["light", "dark", "contrast"] : ["light"]) {
      const session = `u2572-${process.pid}-${theme}`;
      const profile = mkdtempSync(join(tmpdir(), "u2572-"));
      const browser = async (...args: string[]) => (await exec(agentBrowserExecutable, ["--session", session, "--json", ...args], { maxBuffer: 8 * 1024 * 1024, timeout: 25_000 })).stdout;

      const read = async <T,>(expression: string): Promise<T> => {
        // SAFETY: agent-browser wraps the result of the constant expressions below in this envelope.
        const result = JSON.parse(await browser("eval", expression)) as { success: boolean; data: { result: T }; error?: string };

        if (!result.success) throw new Error(result.error);

        return result.data.result;
      };

      const capture = async (name: string) => {
        if (!captures) return;

        const directory = join(captures, process.env.ROUNDUP_CAPTURE_PHASE ?? "head");
        mkdirSync(directory, { recursive: true });
        await browser("screenshot", join(directory, `${theme}-${name}.png`));
        writeFileSync(join(directory, `${theme}-${name}.checks.json`), JSON.stringify(await read("window.__checks()"), null, 2));
      };

      try {
        const args = ["--profile", profile];

        if (theme === "contrast") args.push("--args", "--force-high-contrast");

        await browser(...args, "open", new URL("/harness.html?view=workstreams&items=1&tabs=1&seed=tree-40", origin).href);
        await browser("set", "viewport", "1512", "950");
        await browser("set", "media", theme === "dark" ? "dark" : "light");
        await browser("wait", "--fn", "!!window.__fake && !!document.querySelector('.rail-row')");
        await browser("press", "Meta+k");
        await browser("press", "k");
        await browser("wait", "--fn", "!!document.querySelector('.switcher input')");

        const behind = await read<{ x: number; y: number }>("(() => { window.__sp13=[]; for (const type of ['pointerdown','mousedown','click']) document.querySelector('[role=tree]').addEventListener(type,()=>window.__sp13.push(type),true); const r=document.querySelector('.rail-row').getBoundingClientRect(); return {x:Math.round(r.x+20),y:Math.round(r.y+r.height/2)}; })()");
        const press = async () => { await browser("mouse", "move", String(behind.x), String(behind.y)); await browser("mouse", "down"); await browser("mouse", "up"); };

        await press();
        await browser("wait", "--fn", "!document.querySelector('.switcher')");
        expect(await read("window.__sp13")).toEqual([]);
        await press();
        expect(await read("window.__sp13")).toEqual(["pointerdown", "mousedown", "click"]);
        await browser("press", "Meta+k");
        await browser("press", "k");
        await browser("wait", "--fn", "!!document.querySelector('.switcher input')");

        if (spacingCaptures) {
          const directory = join(spacingCaptures, process.env.ROUNDUP_CAPTURE_PHASE ?? "head");
          mkdirSync(directory, { recursive: true });
          writeFileSync(join(directory, "revision.json"), JSON.stringify({ revision: process.env.ROUNDUP_CAPTURE_REVISION ?? (await exec("git", ["rev-parse", "HEAD"])).stdout.trim(), seed: "tree-40", theme, renderer: await read("navigator.userAgent"), scale: await read("devicePixelRatio") }, null, 2));
          await browser("record", "start", join(directory, "switcher.webm"));
          await browser("wait", "--fn", "!!window.__fake && !!document.querySelector('.rail-row')");
          await browser("set", "media", "dark");
          await read("(() => { const app=window.__fake.app; const nodes=app.handlers['rail.tree'](); app.handlers['rail.tree']=()=>nodes.map((n,i)=>i===0?{...n,name:'new destination with a long name 調査 🧭 repeated for truncation'}:n); window.__fake.emit({actor:{kind:'user',id:'you',parent:null},name:'rail.changed'}); })()");
          await browser("press", "Meta+k");
          await browser("press", "k");
          await browser("wait", "--fn", "!!document.querySelector('.switcher input')");

          await browser("fill", ".switcher input", "new");
          await browser("press", "ArrowDown");
          await browser("record", "stop");

          for (const [width, height] of [[1280, 800], [1512, 950]]) {
            await browser("set", "viewport", String(width), String(height));

            for (const [name, query] of [["empty", ""], ["mixed", "new"], ["action-only", "Agent with prompt"], ["no-match", "zzzz-no-match"]]) {
              await browser("fill", ".switcher input", query!);
              await browser("screenshot", join(directory, `${width}-${name}.png`));
              writeFileSync(join(directory, `${width}-${name}.checks.json`), JSON.stringify(await read("window.__checks()"), null, 2));
            }

            await browser("fill", ".switcher input", "new");
            await browser("press", "ArrowDown");
            await browser("screenshot", join(directory, `${width}-actions-boundary.png`));
            writeFileSync(join(directory, `${width}-actions-boundary.checks.json`), JSON.stringify(await read("window.__checks()"), null, 2));
            await browser("press", "ArrowDown");
            await browser("press", "ArrowDown");
            await browser("press", "ArrowDown");
            await browser("screenshot", join(directory, `${width}-last-action.png`));
            writeFileSync(join(directory, `${width}-last-action.checks.json`), JSON.stringify(await read("window.__checks()"), null, 2));
          }
        }

        for (const [name, query] of [["empty", ""], ["new", "new"], ["action-only", "Agent with prompt"], ["no-match", "zzzz-no-match"]]) {
          await read(`(() => { const f=document.querySelector('.switcher input'); f.value=${JSON.stringify(query)}; f.dispatchEvent(new Event('input',{bubbles:true})); })()`);
          await capture(name!);
        }

        await read("(() => { const f=document.querySelector('.switcher input'); f.value='New Terminal'; f.dispatchEvent(new Event('input',{bubbles:true})); window.__fake.failNext(-32003,'Terminal creation rejected', 'terminal.open'); window.__before=window.__fake.app.calls.length; })()");
        await browser("press", "Enter");
        await browser("wait", "--fn", "!document.querySelector('.switcher') && [...document.querySelectorAll('[role=alert]')].some(e=>e.textContent.includes('Terminal creation rejected'))");
        const calls = await read<{ method: string; params: unknown }[]>("window.__fake.app.calls.slice(window.__before).filter(c=>['terminal.open','terminal.write'].includes(c.method))");

        expect(calls).toEqual([]);
        await capture("failure");

        if (userActionCaptures) {
          await browser("press", "Meta+k");
          await browser("press", "k");
          await browser("wait", "--fn", "!!document.querySelector('.switcher input')");
          await capture("failure-switcher-open");
        }

        if (spacingCaptures) {
          const directory = join(spacingCaptures, process.env.ROUNDUP_CAPTURE_PHASE ?? "head");

          for (const [width, height] of [[1280, 800], [1512, 950]]) {
            await browser("set", "viewport", String(width), String(height));
            await browser("screenshot", join(directory, `${width}-failure.png`));
            writeFileSync(join(directory, `${width}-failure.checks.json`), JSON.stringify(await read("window.__checks()"), null, 2));
          }
        }

        const failureCaptures = captureDir("P3557c");

        if (failureCaptures) {
          mkdirSync(failureCaptures, { recursive: true });
          await browser("record", "start", join(failureCaptures, "dismiss.webm"));
          await browser("wait", "--fn", "!!window.__fake && !!document.querySelector('.rail-row')");
          await browser("set", "media", "dark");
          await browser("press", "Meta+k");
          await browser("press", "k");
          await browser("wait", "--fn", "!!document.querySelector('.switcher input')");
          await read("(() => { Storage.prototype.setItem=()=>{throw new Error('full')}; Object.defineProperty(navigator,'clipboard',{configurable:true,value:{writeText:()=>Promise.reject(new Error('denied'))}}); const f=document.querySelector('.switcher input'); f.value='  é 🧭 東京  '; f.dispatchEvent(new Event('input',{bubbles:true})); f.setSelectionRange(2,9,'backward'); f.dispatchEvent(new Event('keyup',{bubbles:true})); })()");
          await browser("find", "role", "button", "click", "--name", "Copy query", "--exact");
          await browser("wait", "--fn", "[...document.querySelectorAll('.switcher [role=alert]')].some(e=>e.textContent.includes('Copy failed'))");

          for (const step of ["before", "after"]) {
            if (step === "after") await browser("find", "role", "button", "click", "--name", "Close", "--exact");
            await browser("screenshot", join(failureCaptures, `${step}.png`));
            writeFileSync(join(failureCaptures, `${step}.checks.json`), JSON.stringify(await read("window.__checks()"), null, 2));
          }

          await browser("record", "stop");
        }
      } finally {
        try { await browser("close"); } finally { rmSync(profile, { recursive: true, force: true }); }
      }
    }
  } finally { await server.close(); }
}, 60_000);
