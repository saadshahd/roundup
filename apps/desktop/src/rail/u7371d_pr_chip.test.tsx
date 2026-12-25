import type { WorktreeState } from "@contracts/agent/WorktreeState";
import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { agent } from "../testing/nodes";
import { mountRail, rowOf } from "./railFixture";

afterEach(cleanup);

const at = { path: "/p/a", branch: "a", base: "base", adopted: false };

const serve = async (state: WorktreeState) => {
  const mounted = await mountRail([agent("a", "idle", "ok", { worktree: at })]);

  await waitFor(() => expect(mounted.connected.worktrees.read("a")?.failure).toBeNull());
  mounted.app.emit({ actor: { kind: "ext", id: "wt", parent: null }, name: "agent.worktreeState", data: { id: "a", state } });

  return mounted;
};

const ci = { state: "passed", stale: false } as const;

it("u7371d_pr_chip_click_opens_its_url_once_and_selects_nothing", async () => {
  const url = "https://github.com/acme/app/pull/9650";
  const { app, connected } = await serve({ ahead: 1, behind: 0, dirty: false, ci, pr: { number: 9650, stale: false, draft: false, url } });
  const chip = await screen.findByRole("button", { name: "PR #9650, Checks passed, opens in browser" });

  expect(app.openedTargets).toEqual([]);
  const selected = connected.rail.selected();

  fireEvent.click(chip);
  expect(app.openedTargets).toEqual([{ kind: "url", url }]);
  expect(connected.rail.selected()).toBe(selected);
  expect(rowOf("a").dataset.selected).not.toBe("true");
});

it("u7371d_ci_chip_and_a_pr_with_no_url_stay_pictures", async () => {
  await serve({ ahead: 1, behind: 0, dirty: false, ci, pr: { number: 9650, stale: false } });
  const chip = await screen.findByLabelText("PR #9650, Checks passed");

  expect(chip.getAttribute("role")).toBe("img");
  expect(screen.queryByRole("button", { name: /PR #9650/ })).toBeNull();
});
