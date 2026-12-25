import type { WorktreeState } from "@contracts/agent/WorktreeState";
import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { agent, mode } from "../testing/nodes";
import { mountRail, rowOf } from "./railFixture";

afterEach(cleanup);

const worktree = { path: "/p/a", branch: "a", base: "base", adopted: false };

const serve = async (state: WorktreeState | null, over: Parameters<typeof agent>[3] = {}) => {
  const mounted = await mountRail([agent("a", "idle", "ready", { worktree, ...over }), agent("b", "idle", "ready")]);

  await waitFor(() => expect(mounted.connected.worktrees.read("a")?.failure).toBeNull());

  if (state) mounted.app.emit({ actor: { kind: "ext", id: "wt", parent: null }, name: "agent.worktreeState", data: { id: "a", state } });

  return mounted;
};

const ci = { state: "running", stale: false } as const;

const mark = () => document.querySelector<HTMLElement>(".pr-mark");

it("rrt1_focus_and_selection_add_no_text_to_a_row", async () => {
  await serve({ ahead: 1, behind: 0, dirty: false, ci, pr: { number: 12289, stale: false, url: "https://x/pull/12289" } });
  await waitFor(() => expect(mark()).toBeTruthy());

  const row = rowOf("a");
  const resting = row.querySelector(".name-group")?.textContent;
  const text = () => [...row.querySelectorAll(":scope > *:not(.row-end), .row-end > *:not(.row-age):not(.row-icons)")].map(part => part.textContent).join("|");
  const restingRow = text();
  const marks = row.querySelectorAll(".pr-mark").length;

  fireEvent.pointerEnter(row);
  fireEvent.mouseDown(row);
  row.focus();
  fireEvent.click(row);
  await waitFor(() => expect(row.hasAttribute("data-selected")).toBe(true));

  expect(row.querySelector(".name-group")?.textContent).toBe(resting);
  expect(text()).toBe(restingRow);
  expect(row.querySelectorAll(".pr-mark").length).toBe(marks);
});

it("rrt2_an_open_draft_and_needy_pr_show_one_mark_each", async () => {
  await serve({ ahead: 0, behind: 0, dirty: false, ci, pr: { number: 1, stale: false, draft: false } });
  await waitFor(() => expect(mark()).toBeTruthy());
  expect(rowOf("a").querySelectorAll(".pr-mark").length).toBe(1);
  expect(mark()?.querySelector("svg")?.getAttribute("class")).toContain("git-pull-request");
  expect(mark()?.hasAttribute("data-need")).toBe(false);
  cleanup();

  await serve({ ahead: 0, behind: 0, dirty: false, ci, pr: { number: 1, stale: false, draft: true } });
  await waitFor(() => expect(mark()?.querySelector("svg")?.getAttribute("class")).toContain("git-pull-request-draft"));
  cleanup();

  for (const need of ["conflicts", "behind", "check-failed"] as const) {
    await mountRail([agent("n", "idle", "ready", { pr_need: need, pr_number: 4 })]);
    expect(mark()?.getAttribute("data-need")).toBe(need);
    cleanup();
  }
});

it("rrt2_a_row_with_no_pr_shows_no_mark_and_no_ci", async () => {
  await serve({ ahead: 0, behind: 0, dirty: false, ci });
  await waitFor(() => expect(rowOf("a").querySelector(".row-age")).toBeTruthy());
  expect(mark()).toBeNull();
});

it("rrt2_a_mode_shows_no_pr_mark", async () => {
  await mountRail([mode("m", "do it", { pr_number: 3 })]);
  expect(mark()).toBeNull();
});

it.each([
  [{ ci: { state: "running", stale: false } }, "PR #12289, Checks running"],
  [{ ci: { state: "failed", stale: false } }, "PR #12289, Checks failed"],
  [{ ci: { state: "no-ci", stale: false } }, "PR #12289, No checks"],
  [{}, "PR #12289"],
] as const)("rrt3_the_tooltip_words_per_state: %j", async (facts, words) => {
  await serve({ ahead: 0, behind: 0, dirty: false, ...facts, pr: { number: 12289, stale: false } });
  await waitFor(() => expect(mark()?.getAttribute("aria-label")).toBe(words));
});

it("rrt3_an_old_read_is_said_once", async () => {
  const readAt = Math.floor((Date.now() - 11 * 60_000 - 1_000) / 1000);

  await serve({ ahead: 0, behind: 0, dirty: false, ci: { state: "running", stale: true, read_at: readAt }, pr: { number: 12289, stale: true, read_at: readAt } });
  await waitFor(() => expect(mark()?.getAttribute("aria-label")).toBe("PR #12289, Checks running, read 11m ago"));
});

it("rrt3_a_click_opens_the_url_once_and_selects_nothing", async () => {
  const url = "https://github.com/acme/app/pull/12289";
  const { app } = await serve({ ahead: 0, behind: 0, dirty: false, ci, pr: { number: 12289, stale: false, url } });
  const button = await screen.findByRole("button", { name: "PR #12289, Checks running, opens in browser" });

  fireEvent.click(button);
  expect(app.openedTargets).toEqual([{ kind: "url", url }]);
  expect(rowOf("a").dataset.selected).not.toBe("true");
});

it("rrt3_no_url_is_a_picture_with_the_same_tooltip", async () => {
  await serve({ ahead: 0, behind: 0, dirty: false, ci, pr: { number: 12289, stale: false } });
  await waitFor(() => expect(mark()?.getAttribute("role")).toBe("img"));
  expect(mark()?.getAttribute("aria-label")).toBe("PR #12289, Checks running");
});

it("rrt6_the_level_is_in_the_state_tooltip_only", async () => {
  await mountRail([agent("q", "idle", "ready", { alert_level: "quiet" }), agent("l", "idle", "ready", { alert_level: "all" }), agent("d", "idle", "ready")]);

  expect(rowOf("q").querySelector("[aria-label*='Alerts: Quiet']")).toBeTruthy();
  expect(rowOf("l").querySelector("[aria-label*='Alerts: All']")).toBeTruthy();
  expect(rowOf("d").querySelector("[aria-label*='Alerts:']")).toBeNull();
});

it("grc4_the_pr_mark_says_github_is_refusing_only_while_its_read_is_old", async () => {
  const read_at = Math.floor(Date.now() / 1000) - 11 * 60;
  const pr = { number: 12289, stale: true, read_at, url: "https://x/pull/12289" };
  const { app } = await serve({ ahead: 0, behind: 0, dirty: false, ci, pr, github_refusing: true });
  const name = () => mark()?.getAttribute("aria-label");

  const said = "PR #12289, Checks running, read 11m ago, GitHub is refusing calls";
  const button = await screen.findByRole("button", { name: `${said}, opens in browser` });

  fireEvent.pointerEnter(button, { pointerType: "mouse" });
  const tip = await screen.findByRole("tooltip");

  expect(button.getAttribute("aria-label")).toBe(`${tip.textContent}, opens in browser`);

  app.emit({ actor: { kind: "ext", id: "wt", parent: null }, name: "agent.worktreeState", data: { id: "a", state: { ahead: 0, behind: 0, dirty: false, ci, pr: { ...pr, stale: false } } } });
  await waitFor(() => expect(name()).toBe("PR #12289, Checks running, opens in browser"));
});
