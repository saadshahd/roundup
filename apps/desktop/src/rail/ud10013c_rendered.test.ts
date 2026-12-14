import { afterAll, beforeAll, expect, it } from "vitest";
import { dialogFit } from "../testing/dialogFit";
import { closeCreateLane, fresh, lane, openCreateLane } from "./u5555Browser";

beforeAll(() => openCreateLane(), 60_000);

afterAll(() => closeCreateLane(), 60_000);

const REFUSED = 40;

it("ud10013c_adopt_worktree_is_height_bounded_and_close_stays_visible", async () => {
  await fresh("tree-40");
  await lane.evaluate(`(() => {
    const refused = ${REFUSED};
    const rows = [
      ...Array.from({ length: 4 }, (_, n) => ({ path: '/w/feature-' + n, branch: 'feature-' + n, ahead: 84, dirty: n === 0, changed: 0, refusal: null })),
      ...Array.from({ length: refused }, (_, n) => ({ path: '/w/detached-' + n, branch: null, ahead: 0, dirty: false, changed: 0, refusal: 'detached_head' })),
    ];
    window.__fake.app.handlers['agent.adoptable'] = () => rows;
    return true;
  })()`);
  await lane.browser("click", "[aria-label=\"Create\"]");
  await lane.until("!!document.querySelector('[role=menu]')");
  await lane.browser("click", "[role=menuitem][data-value=adopt-worktree]");
  await lane.until("!!document.querySelector('.adopt-dialog [aria-expanded]')");
  await lane.evaluate("(() => { document.querySelector('.adopt-dialog [aria-expanded=false]')?.click(); return true; })()");
  await lane.capture("UD10013c", "adopt-open");

  const failures = await lane.evaluate<string[]>(dialogFit(".adopt-dialog"));

  expect(failures).toEqual([]);
}, 120_000);
