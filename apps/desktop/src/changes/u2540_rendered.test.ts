import { agentBrowserExecutable } from "../testing/chromePage";
import { execFile } from "node:child_process";
import type { ExecFileException } from "node:child_process";
import { promisify } from "node:util";
import { mkdtemp, mkdir, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, beforeAll, expect, it } from "vitest";
import { appServer, type AppServer } from "../testing/appServer";
import type { Checks } from "../testing/checks";
import { captureDir } from "../testing/captures";
import { copy } from "./copy";

const exec = promisify(execFile);

const REFUSED = `(document.querySelector('.module-file .pane-line')?.textContent ?? "").includes(${JSON.stringify(copy.fileUnread)})`;

let server: AppServer;

let profile: string;

let session: string;

const browser = async (...args: string[]) => {
  const { stdout } = await exec(agentBrowserExecutable, ["--session", session, "--json", ...args], { timeout: 60_000, maxBuffer: 8 * 1024 * 1024 }).catch((error: ExecFileException & { stdout?: string; stderr?: string }) => {
    if (error instanceof Error && "stdout" in error && "stderr" in error) throw new Error(`${error.message}\n${String(error.stdout)}\n${String(error.stderr)}`);

    throw error;
  });

  // SAFETY: agent-browser returns its own JSON envelope in this isolated session.
  const response = JSON.parse(stdout) as { success: boolean; error?: string; data: { result: unknown } };

  if (!response.success) throw new Error(response.error);

  return response.data.result;
};

const wait = (expression: string) => browser("wait", "--fn", expression);

const open = async (path: string) => { await browser("open", new URL(path, server.resolvedUrls.local[0]).href); await wait("!!window.__fake && !!document.querySelector('.changes-icon')"); };

const click = (name: string) => browser("find", "role", "button", "click", "--name", name, "--exact");

const openBatch = async () => {
  await browser("eval", "(() => { if (!document.querySelector('[aria-label=Notes]')) [...document.querySelectorAll('.note-batch button')].find(button => /^\\d+ notes?$/.test(button.textContent ?? '')).click(); })()");
  await wait("!!document.querySelector('[aria-label=Notes]')");
};

const startNote = async () => { await browser("eval", "document.querySelector('.diff-content').focus()"); await browser("press", "n"); };

const showDiff = async () => {
  await browser("click", ".changes-icon");
  await wait("!!document.querySelector('.changes-side [data-key]')");
  await browser("click", '.changes-side [data-key]');
  await wait("!!document.querySelector('diffs-container')?.shadowRoot?.querySelector('[data-line]')");
};

const capture = async (name: string, id = "U2540") => {
  const checks = await browser("eval", "window.__checks()");
  const dir = captureDir(id);

  if (dir) {
    await mkdir(dir, { recursive: true });
    await writeFile(join(dir, `${name}.checks.json`), JSON.stringify(checks, null, 2));
    await browser("screenshot", join(dir, `${name}.png`));
  }

  console.log(name, JSON.stringify(checks));

  // SAFETY: this expression calls the harness's typed observer directly.
  return checks as Checks;
};

beforeAll(async () => {
  profile = await mkdtemp(join(tmpdir(), "u2540-browser-"));
  session = `u2540-${profile.split("/").at(-1)}`;
  server = await appServer();
  await browser("--profile", profile, "open", new URL("/src/changes/u2540.html", server.resolvedUrls.local[0]).href);
  await browser("set", "viewport", "1512", "950");
}, 90_000);

afterAll(async () => {
  try { await browser("close"); } finally { await server?.close();

 if (profile) await rm(profile, { recursive: true, force: true }); }
});

it("u2540b_pointer_and_keyboard_select_lines", async () => {
  await open("/src/changes/u2540.html");
  await showDiff();
  await wait("!!document.querySelector('diffs-container')?.shadowRoot?.querySelector('[data-column-number]')");
  await browser("eval", `(() => {
    const root = document.querySelector('diffs-container').shadowRoot;
    const numbers = [...root.querySelectorAll('[data-line-type="change-addition"][data-column-number]')];
    numbers[0].dispatchEvent(new MouseEvent('click', { bubbles: true, composed: true }));
    numbers[1].dispatchEvent(new MouseEvent('click', { bubbles: true, composed: true, shiftKey: true }));
  })()`);
  await startNote();
  await browser("find", "label", "Note", "fill", "pointer note");
  await click("Save");
  await openBatch();
  expect(await browser("eval", "(async () => { const { notesFor } = await import('/src/changes/notes.ts'); return notesFor(window.__fake.app, window.__fake.app.opened.project.path).list('agent-1').map(({ side, start, end, text }) => ({ side, start, end, text })); })()")).toEqual([{ side: "new", start: 1, end: 2, text: "pointer note" }]);
  await startNote();
  await wait("!!document.querySelector('[aria-label=\"Line note\"]')");
  await browser("find", "role", "tab", "click", "--name", "Old", "--exact");
  await wait("document.querySelector('.note-form [role=tab][aria-selected=true]')?.textContent === 'Old'");
  await browser("find", "label", "Start line", "fill", "1");
  await browser("find", "label", "End line", "fill", "2");
  await browser("find", "label", "Note", "fill", "keyboard range");
  await click("Save");
  await wait("document.querySelector('[aria-label=\"Notes\"]').textContent.includes('keyboard range')");
  expect(await browser("eval", "(async () => { const { notesFor } = await import('/src/changes/notes.ts'); return notesFor(window.__fake.app, window.__fake.app.opened.project.path).list('agent-1').map(({ side, start, end, text }) => ({ side, start, end, text })); })()")).toEqual([
    { side: "new", start: 1, end: 2, text: "pointer note" },
    { side: "old", start: 1, end: 2, text: "keyboard range" },
  ]);
  await capture("pointer-and-keyboard-notes");

  const recoveryCapture = captureDir("U2773e");

  if (recoveryCapture) {
    await mkdir(recoveryCapture, { recursive: true });
    await browser("record", "start", join(recoveryCapture, "dense-retention-recovery.webm"));
    await browser("set", "viewport", "1512", "950");
    await browser("set", "media", "dark");

    for (const state of ["dense", "dense&retention"]) {
      await open(`/src/changes/u2540.html?${state}`);
      await showDiff();
      await openBatch();
      await wait("document.querySelectorAll('[aria-label=Notes] > li').length === 100");

      if (state.includes("retention")) await wait("!!document.querySelector('.app-toasts [role=alert]')");
      await capture(state.includes("retention") ? "dense-retention-failed" : "dense-before-failure", "U2773e");
    }

    await click("Review recovery options");
    await wait("!!document.querySelector('.note-recovery [role=alert]') && !!document.querySelector('.note-recovery .diff-actions')");
    await capture("dense-recovery-actions", "U2773e");
    await browser("record", "stop");
  }
}, 60_000);


it("u5646a_b_c_d_dense_refresh_retains_reader", async () => {
  await browser("set", "media", "dark");
  const recording = captureDir("U5646a");

  if (recording) {
    await mkdir(recording, { recursive: true });
    await browser("record", "start", join(recording, "dense-refresh.webm"));
  }

  await browser("set", "viewport", "1512", "950");
  await browser("set", "media", "dark");
  await open("/src/changes/u2540.html?dense");
  await showDiff();
  await openBatch();
  await wait("!!document.querySelector('diffs-container')?.shadowRoot?.querySelector('[data-column-number]') && document.querySelectorAll('[aria-label=Notes] > li').length === 100");
  await browser("eval", `(() => {
    window.__retainedDiff = document.querySelector('diffs-container');
    const root = window.__retainedDiff.shadowRoot;
    const lines = [...root.querySelectorAll('[data-line-type="change-deletion"][data-column-number]')];
    lines[0].dispatchEvent(new MouseEvent('click', { bubbles: true, composed: true }));
  })()`);
  await browser("eval", `(() => {
    const lines = [...window.__retainedDiff.shadowRoot.querySelectorAll('[data-line-type="change-deletion"][data-column-number]')];
    lines[1].dispatchEvent(new MouseEvent('click', { bubbles: true, composed: true, shiftKey: true }));
    document.querySelector('.diff-content').focus();
  })()`);
  await browser("eval", "(async () => { await window.__worktrees.refresh('agent-1'); await window.__worktrees.refresh('agent-1'); })()");
  await wait("document.activeElement?.classList.contains('diff-content')");
  expect(await browser("eval", "document.querySelector('diffs-container') === window.__retainedDiff")).toBe(true);
  await capture("dense-equal-refresh", "U5646a");
  await capture("dense-fallback-retained", "U5646c");
  await browser("press", "n");
  expect(await browser("eval", "[...document.querySelectorAll('.note-form input[type=number]')].map(input => input.value)")).toEqual(["1", "2"]);
  await browser("find", "label", "Note", "fill", "Updated annotation after unchanged refresh");
  await click("Save");
  await wait("document.querySelectorAll('[aria-label=Notes] > li').length === 101");
  expect(await browser("eval", "document.querySelector('diffs-container') === window.__retainedDiff")).toBe(true);
  await capture("dense-annotation-updated", "U5646b");
  await browser("eval", `(() => {
    window.__comparisonHandler = window.__fake.app.handlers['agent.compareFile'];
    window.__fake.app.handlers['agent.compareFile'] = () => { throw new Error('Worktree read refused; retry loading this diff'); };
    return window.__worktrees.refresh('agent-1');
  })()`);
  await wait(REFUSED);
  const checks = await capture("dense-refresh-failure", "U5646d");

  expect(checks.D2.status).toBe("pass");
  expect(checks.D5.status).toBe("pass");
  expect(checks.D6.status).toBe("pass");
  await browser("eval", "window.__fake.app.handlers['agent.compareFile'] = window.__comparisonHandler");
  await click("Retry");
  await browser("eval", "window.__worktrees.refresh('agent-1')");
  await wait("!" + REFUSED);
  expect(await browser("eval", "document.querySelector('diffs-container') === window.__retainedDiff")).toBe(true);
  await capture("dense-recovered", "U5646d");

  if (recording) await browser("record", "stop");
}, 60_000);
