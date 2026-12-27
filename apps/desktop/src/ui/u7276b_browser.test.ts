import { afterAll, beforeAll, it } from "vitest";
import { browser, closeBrowser, openBrowser, read } from "./u484Browser";
import { expectControlPressNeverDrags, harness, liftAndEscape, pointIn, todos } from "./u7276Browser";

beforeAll(openBrowser, 90_000);

afterAll(closeBrowser);

const changesIcon = async () => {
  await read(`(() => {
    window.__fake.app.handlers['agent.ownedChanges'] = () => ({ groups: [{ repo: '/p', checkout: '/p', branch: 'main', base: 'main', base_commit: "1111111", files: [{ path: 'a.ts', status: 'modified', line: 1, counts: null, blob: null }] }] });
    window.__fake.setStatus('tokens', 'idle', 'idle');
    return true;
  })()`);
};

const chip = async () => {
  await read("(() => { window.__fake.app.emit({ actor: { kind: 'ext', id: 'wt', parent: null }, name: 'agent.worktreeState', data: { id: 'worktree-agent', state: { ahead: 2, behind: 0, dirty: false, ci: { state: 'passed', stale: false }, pr: { number: 9, stale: false, url: 'https://x/pull/9' } } } }); return true; })()");
  const rendered = "!!document.querySelector('.rail-row[data-id=\"worktree-agent\"] .pr-mark')";
  await browser("wait", "--fn", rendered);
  await browser("eval", `document.querySelector('.rail-row[data-id="worktree-agent"]').focus()`);
};

const renameField = async () => {
  await browser("eval", `document.querySelector('.rail-row[data-id="tokens"]').focus()`);
  await browser("press", "F2");
};

const CONTROLS = [
  { control: "hover icon", seed: "tree-40", open: null, target: '.rail-row[data-id="tokens"] .row-icons button' },
  { control: "changes icon", seed: "tree-40", open: changesIcon, target: '.rail-row[data-id="tokens"] .changes-icon' },
  { control: "chevron", seed: "tree-40", open: null, target: ".rail-row .rail-chevron" },
  { control: "tick box", seed: "tree-40", open: todos, target: '.todos-tab [data-todo="1"] input[type=checkbox]' },
  { control: "rename field", seed: "tree-40", open: renameField, target: '.rail-row[data-id="tokens"] input' },
  { control: "pr mark", seed: "resources", open: chip, target: '.rail-row[data-id="worktree-agent"] .pr-mark' },
] as const;

it.each(CONTROLS)("u7276b_a_press_on_a_control_never_drags ($control)", expectControlPressNeverDrags, 60_000);

it("u7276b_a_todo_title_button_drags", async () => {
  const surface = '.todos-tab [data-todo="1"] .todo-row-button';
  await harness("tree-40", todos, surface);
  await liftAndEscape(surface, await pointIn(surface, null), 6);
}, 60_000);
