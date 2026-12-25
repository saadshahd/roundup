import { afterAll, beforeAll, it } from "vitest";
import { browser, closeBrowser, openBrowser, read } from "./u484Browser";
import { expectControlPressNeverDrags } from "./u7276Browser";

beforeAll(openBrowser, 90_000);

afterAll(closeBrowser);

const chip = async () => {
  await read("(() => { window.__fake.app.emit({ actor: { kind: 'ext', id: 'wt', parent: null }, name: 'agent.worktreeState', data: { id: 'worktree-agent', state: { ahead: 2, behind: 0, dirty: false, ci: { state: 'passed', stale: false }, pr: { number: 9, stale: false, url: 'https://x/pull/9' } } } }); return true; })()");
  const rendered = "!!document.querySelector('.rail-row[data-id=\"worktree-agent\"] .pr-mark')";
  await browser("wait", "--fn", rendered);
  await browser("eval", `document.querySelector('.rail-row[data-id="worktree-agent"]').focus()`);
};

const CONTROLS = [
  { control: "pr mark", seed: "resources", open: chip, target: '.rail-row[data-id="worktree-agent"] .pr-mark' },
] as const;

it.each(CONTROLS)("u7276b_a_press_on_a_control_never_drags ($control)", expectControlPressNeverDrags, 60_000);
