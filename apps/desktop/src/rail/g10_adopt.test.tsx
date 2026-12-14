import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { agent } from "../testing/nodes";
import { adoptRefusedSaid, copy } from "./copy";
import { mountRail, pinnedAdd, railCallsTo } from "./railFixture";

afterEach(cleanup);

it("g10_the_user_picks_a_listed_worktree_and_adopt_sends_the_branch_shown", async () => {
  const m = await mountRail([agent("a", "idle", "")]);
  m.app.handlers["agent.adoptable"] = () => [
    { path: "/w/feature", branch: "feature", ahead: 2, dirty: true, changed: 3, refusal: null },
    { path: "/w/owned", branch: "roundup/agent-x", ahead: 0, dirty: false, changed: 0, refusal: "owned_branch" },
  ];
  m.app.handlers["agent.adopt"] = () => agent("n", "idle", "", { name: "feature" });
  fireEvent.click(pinnedAdd());
  fireEvent.click(await screen.findByRole("menuitem", { name: /^Adopt Worktree/ }));
  await screen.findByText(copy.adoptRefusedCount(1, adoptRefusedSaid(1, "owned_branch")));
  expect(screen.queryByRole("option", { name: /roundup\/agent-x/ })).toBeNull();
  expect(railCallsTo(m.app, "agent.adopt")).toEqual([]);
  fireEvent.click(await screen.findByRole("option", { name: /feature/ }));
  await waitFor(() => expect(railCallsTo(m.app, "agent.adopt")).toEqual([{ path: "/w/feature", branch: "feature", parent: null }]));
});

it("g10_focus_moving_inside_the_adopt_dialog_keeps_it_open", async () => {
  const m = await mountRail([agent("a", "idle", "")]);
  m.app.handlers["agent.adoptable"] = () => [{ path: "/w/feature", branch: "feature", ahead: 0, dirty: false, changed: 0, refusal: null }];
  fireEvent.click(pinnedAdd());
  fireEvent.click(await screen.findByRole("menuitem", { name: /^Adopt Worktree/ }));
  await screen.findByRole("option", { name: /feature/ });
  fireEvent.focusIn(screen.getByRole("dialog"));
  await new Promise(resolve => setTimeout(resolve, 50));
  expect(screen.getByRole("option", { name: /feature/ })).toBeTruthy();
});

it("ud10013b_refused_worktrees_collapse_to_one_count_line", async () => {
  const m = await mountRail([agent("a", "idle", "")]);
  m.app.handlers["agent.adoptable"] = () => [
    { path: "/w/feature", branch: "feature", ahead: 84, dirty: false, changed: 0, refusal: null },
    ...Array.from({ length: 13 }, (_, n) => ({ path: `/w/detached-${n}`, branch: null, ahead: 0, dirty: false, changed: 0, refusal: "detached_head" })),
  ];
  fireEvent.click(pinnedAdd());
  fireEvent.click(await screen.findByRole("menuitem", { name: /^Adopt Worktree/ }));
  const line = await screen.findByRole("button", { name: "13 Worktrees have no branch checked out." });

  expect(line.getAttribute("aria-expanded")).toBe("false");
  expect(screen.getAllByText(/have no branch checked out/)).toHaveLength(1);
  fireEvent.click(line);
  expect(line.getAttribute("aria-expanded")).toBe("true");
  expect(screen.getAllByRole("listitem")).toHaveLength(13);
  expect(screen.getAllByText(/have no branch checked out/)).toHaveLength(1);
});

it("ud10013b_no_refused_worktree_shows_no_count_line", async () => {
  const m = await mountRail([agent("a", "idle", "")]);
  m.app.handlers["agent.adoptable"] = () => [{ path: "/w/feature", branch: "feature", ahead: 1, dirty: false, changed: 0, refusal: null }];
  fireEvent.click(pinnedAdd());
  fireEvent.click(await screen.findByRole("menuitem", { name: /^Adopt Worktree/ }));
  await screen.findByRole("option", { name: /feature/ });
  expect(screen.queryByText(/Worktrees? (have|has)/)).toBeNull();
});
