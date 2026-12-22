import { notices } from "../testing/notices";
import { ToastHost } from "../testing/toastHost";
import type { WorktreeState } from "@contracts/agent/WorktreeState";
import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { Event as DaemonEvent } from "@contracts/Event";
import { agent, doorOf } from "../testing/nodes";
import { ConnectedProjectContext } from "../state/connectedProject";
import { WorktreeControl } from "../changes/WorktreeControl";
import { mountRail, rowOf, rowGlyph as glyphOf, settled } from "./railFixture";
import { railAge } from "../shelf/Age";

const worktree = { path: "/p/a", branch: "topic", base: "base", adopted: false };

const send = (app: { emit: (event: DaemonEvent) => void }, id: string, state: WorktreeState) =>
  app.emit({ actor: { kind: "ext", id: "wt", parent: null }, name: "agent.worktreeState", data: { id, state } });

afterEach(cleanup);

it("u2556c_chips_are_accessible_state", async () => {
  const { app, connected } = await mountRail([agent("a", "working", "busy", { worktree }), agent("plain", "idle", "ready")]);
  await waitFor(() => expect(connected.worktrees.read("a")?.failure).toBeNull());
  expect(document.querySelector(".worktree-chip")).toBeNull();
  send(app, "a", { ahead: 9, behind: 0, dirty: false, ci: { state: "failed", stale: false }, pr: { number: 2531, stale: true } });
  const ci = await screen.findByLabelText("CI failed");
  const pr = screen.getByLabelText("PR #2531, stale");

  for (const state of [ci, pr]) {
    expect(state.getAttribute("role")).toBe("img");
    expect(state.tabIndex).toBe(-1);
  }

  expect(ci.dataset.state).toBe("failed");
  expect(pr.dataset.state).toBe("pr");
  expect(pr.dataset.stale).toBe("true");
  fireEvent.click(ci);
  fireEvent.click(pr);
  await settled();
  expect(rowOf("a").hasAttribute("data-selected")).toBe(true);
  expect(app.openedTargets).toEqual([]);
  expect(app.calls.some((call) => call.method === "terminal.spawn")).toBe(false);
  expect(rowOf("plain").querySelector(".worktree-chip")).toBeNull();
});

it("u2556c_updates_preserve_agent_interaction", async () => {
  const { app, connected } = await mountRail([agent("a", "working", "busy", { worktree }), agent("b", "idle", "ready")]);
  connected.rail.select("a");
  const glyph = glyphOf("a");
  const status = doorOf(connected.rail.nodes[0])!.status;
  fireEvent.dblClick(screen.getByText("a"));
  const field = await screen.findByRole("textbox", { name: "Name" });
  field.focus();
  fireEvent.input(field, { target: { value: "my draft" } });
  await waitFor(() => expect(connected.worktrees.read("a")?.failure).toBeNull());
  send(app, "a", { ahead: 4, behind: 0, dirty: false, ci: { state: "running", stale: false } });
  fireEvent.input(field, { target: { value: "my draft" } });
  await screen.findByLabelText("CI running");
  expect(document.activeElement).toBe(field);
  expect(field instanceof HTMLInputElement && field.value).toBe("my draft");
  expect(connected.rail.selected()).toBe("a");
  expect(glyph.isConnected).toBe(true);
  expect(doorOf(connected.rail.nodes[0])!.status).toEqual(status);
  fireEvent.keyDown(field, { key: "Escape" });
  rowOf("a").focus();
  fireEvent.keyDown(rowOf("a"), { key: "ArrowDown" });
  await waitFor(() => expect(document.activeElement).toBe(rowOf("b")));
});

it("u2556d_both_views_share_facts_and_identity", async () => {
  const { app, connected } = await mountRail([agent("a", "working", "busy", { worktree })]);
  connected.rail.select("a");
  app.handlers["agent.changedFiles"] = () => ({ files: [{ path: "src/a.ts", status: "modified", line: 1, counts: null, blob: null }] });
  render(() => <ToastHost><ConnectedProjectContext value={connected}><WorktreeControl /></ConnectedProjectContext></ToastHost>);
  await waitFor(() => expect(connected.worktrees.read("a")?.failure).toBeNull());
  send(app, "a", { ahead: 11, behind: 3, dirty: true, ci: { state: "running", stale: true }, pr: { number: 42, stale: false } });
  expect((await screen.findByLabelText("CI running, stale")).dataset.state).toBe("running");



});

it("u2556b_local_failure_is_reported_and_refresh_recovers", async () => {
  const { app, connected } = await mountRail([agent("a", "working", "busy", { worktree }), agent("b", "idle", "ready", { worktree: { ...worktree, path: "/p/b" } })]);
  await waitFor(() => expect(connected.worktrees.read("a")?.failure).toBeNull());

  let failed = true;

  app.handlers["agent.worktreeState"] = ({ id }) => {
    if (id === "a" && failed) throw new Error("worktree_missing: /p/a");

    return { ahead: 5, behind: 2, dirty: false, ci: { state: "passed", stale: false } };
  };

  connected.rail.select("a");
  app.handlers["agent.changedFiles"] = () => ({ files: [{ path: "src/a.ts", status: "modified", line: 1, counts: null, blob: null }] });
  render(() => <ToastHost><ConnectedProjectContext value={connected}><WorktreeControl /></ConnectedProjectContext></ToastHost>);
  send(app, "b", { ahead: 5, behind: 2, dirty: false, ci: { state: "passed", stale: false } });
  await connected.worktrees.refresh("a");
  await waitFor(() => expect(rowOf("b").querySelector("[data-state=passed]")?.getAttribute("aria-label")).toBe("CI passed"));
  await waitFor(() => expect(connected.worktrees.read("a")?.failure).not.toBeNull());
  expect(rowOf("a").querySelector(".worktree-chip")).toBeNull();
  failed = false;
  await connected.worktrees.refresh("a");
  await waitFor(() => expect(rowOf("a").querySelector("[data-state=passed]")?.getAttribute("aria-label")).toBe("CI passed"));
  expect(notices("alert")).toEqual([]);

});

it.each(["passed", "no-ci", "conflicts", "error", "unknown"] as const)("u2556c_ci_states_remain_distinct: %s", async (state) => {
  const { app, connected } = await mountRail([agent("a", "idle", "ready", { worktree })]);
  await waitFor(() => expect(connected.worktrees.read("a")?.failure).toBeNull());
  send(app, "a", { ahead: 0, behind: 0, dirty: false, ci: { state, stale: false } });
  await waitFor(() => expect(rowOf("a").querySelector(`[data-state="${state}"]`)).toBeTruthy());
  expect(rowOf("a").querySelector(`[data-state="${state}"]`)?.getAttribute("aria-label")).toBe(state === "no-ci" ? "No CI" : `CI ${state}`);
});

it("wf8928g_folded_state_shows_its_age", async () => {
  const { app, connected } = await mountRail([agent("a", "working", "busy", { worktree })]);
  await waitFor(() => expect(connected.worktrees.read("a")?.failure).toBeNull());
  const readAt = Math.floor((Date.now() - 5 * 60_000 - 1_000) / 1000);
  const age = railAge(readAt * 1000, Date.now());
  send(app, "a", { ahead: 0, behind: 0, dirty: false, ci: { state: "passed", stale: true, read_at: readAt }, pr: { number: 7, stale: false, read_at: readAt } });
  await waitFor(() => expect(document.querySelector(".worktree-chip[data-stale='true']")?.getAttribute("aria-label")).toContain(age));
  expect(document.querySelector(".worktree-chip[data-stale='false']")?.getAttribute("aria-label")).not.toContain(age);
});
