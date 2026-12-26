import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { OwnedChanges } from "@contracts/agent/OwnedChanges";
import { RpcError } from "../app/seam";
import { agent, event } from "../testing/nodes";
import { mountRail, rowOf, settled } from "../rail/railFixture";
import { copy } from "./copy";
import { COMPARISON, take, treeRow } from "./noteHarness";

afterEach(cleanup);

const on = (branch: string): OwnedChanges => ({ groups: [{ repo: "/p", checkout: "/p", branch, base: "main", base_commit: "1111111", files: [{ path: "own.ts", status: "modified", line: 1, counts: { added: 1, removed: 0 }, blob: null, landed: false }] }] });

const mount = async () => {
  const state = { branch: "own/x", gone: false, broken: false, cause: "" };

  const { app } = await mountRail([agent("a", "idle", "ready")], [], () => null, () => false, { pane: true }, [], { name: "p", path: "/p" }, app => {
    app.handlers["agent.ownedChanges"] = () => {
      if (state.broken) throw new RpcError(-32000, "worktree_failed: x");

      return state.gone ? { groups: [] } : on(state.branch);
    };

    app.handlers["agent.compareFile"] = ({ path, group }) => {
      if (state.cause) throw new RpcError(-32602, state.cause);

      if (group?.branch !== state.branch) throw new RpcError(-32602, "unsafe_path: not a repository and branch the Agent wrote in");

      return { ...COMPARISON, oldPath: path, newPath: path };
    };
  });

  return { app, state };
};

const listReads = (app: { calls: { method: string }[] }) => app.calls.filter(call => call.method === "agent.ownedChanges").length;

const call = (tool: string, state: "running" | "done", started: number) => event({ name: "agent.toolCall", data: { id: "a", call: { tool, arguments: "{}", state, started } } });

it("cho1d_retry_on_a_refused_file_reads_the_list_again", async () => {
  const { app, state } = await mount();
  const icon = await within(rowOf("a")).findByRole("button", { name: copy.changedFiles(1) });

  await settled();

  state.branch = "hand/two";
  fireEvent.click(icon);
  take(await treeRow("own.ts"));
  await screen.findByText(/This file cannot be shown/);

  const mark = app.calls.length;

  fireEvent.click(await screen.findByRole("button", { name: "Retry" }));
  await waitFor(() => expect(app.calls.slice(mark).some(call => call.method === "agent.compareFile")).toBe(true), { timeout: 2000 });

  const after = app.calls.slice(mark).filter(call => call.method === "agent.ownedChanges" || call.method === "agent.compareFile");
  const read = after.findIndex(call => call.method === "agent.ownedChanges");
  const file = after.findIndex(call => call.method === "agent.compareFile");

  expect(read).toBeGreaterThanOrEqual(0);
  expect(read).toBeLessThan(file);
  expect(after[file]?.params).toMatchObject({ path: "own.ts", group: { branch: "hand/two" } });
  await waitFor(() => expect(screen.queryByText(/This file cannot be shown/)).toBeNull(), { timeout: 2000 });
});

it("cho1e_opening_reads_the_list_again", async () => {
  const { app, state } = await mount();
  const icon = await within(rowOf("a")).findByRole("button", { name: copy.changedFiles(1) });

  state.gone = true;
  await settled();

  const before = listReads(app);

  fireEvent.click(icon);
  await screen.findByRole("region", { name: "Changes" });
  await waitFor(() => expect(listReads(app)).toBeGreaterThan(before), { timeout: 2000 });
});

it("cho1f_a_bash_call_that_ends_after_another_began_reads_the_list_again", async () => {
  const { app } = await mount();

  await within(rowOf("a")).findByRole("button", { name: copy.changedFiles(1) });
  await settled();

  const before = listReads(app);

  app.emit(call("Bash", "running", 0));
  app.emit(call("Read", "running", 1));
  app.emit(call("Read", "done", 1));
  app.emit(call("Bash", "done", 0));
  await settled();
  expect(listReads(app)).toBeGreaterThan(before);
});

it("cho1d_a_file_that_left_the_list_says_so_on_retry", async () => {
  const { app, state } = await mount();
  const icon = await within(rowOf("a")).findByRole("button", { name: copy.changedFiles(1) });

  await settled();
  state.branch = "hand/two";
  fireEvent.click(icon);
  take(await treeRow("own.ts"));
  await screen.findByText(/This file cannot be shown/);
  app.handlers["agent.ownedChanges"] = () => ({ groups: on("hand/two").groups.map(group => ({ ...group, files: group.files.map(file => ({ ...file, path: "pkg/other.ts" })) })) });
  fireEvent.click(await screen.findByRole("button", { name: "Retry" }));
  await screen.findByText(/no longer differs/, {}, { timeout: 4000 });
});

it("cho1e_the_kept_list_stays_until_the_new_one_lands", async () => {
  const { app } = await mount();
  const icon = await within(rowOf("a")).findByRole("button", { name: copy.changedFiles(1) });
  let land = (_list: OwnedChanges) => {};

  await settled();

  app.handlers["agent.ownedChanges"] = () => new Promise<OwnedChanges>(resolve => { land = resolve; });
  fireEvent.click(icon);
  expect(await treeRow("own.ts")).toBeTruthy();
  land({ groups: [] });
  await waitFor(() => expect(within(rowOf("a")).queryByRole("button", { name: copy.changedFiles(1) })).toBeNull());
});

it("cho1j_a_failed_list_keeps_the_last_good_list_and_its_icon", async () => {
  const { app, state } = await mount();
  const icon = await within(rowOf("a")).findByRole("button", { name: copy.changedFiles(1) });

  await settled();

  const before = listReads(app);

  state.broken = true;
  fireEvent.click(icon);
  await waitFor(() => expect(listReads(app)).toBeGreaterThan(before), { timeout: 2000 });
  await settled();
  expect(await treeRow("own.ts")).toBeTruthy();
  expect(within(rowOf("a")).getByRole("button", { name: copy.changedFiles(1) })).toBeTruthy();
});

it.each([
  ["too_large: 5 MiB", "Too large to show here.", false],
  ["no_permission: x", "roundup has no permission to read this file.", true],
  ["nested_repository: x", "This folder is a repository of its own.", false],
  ["worktree_failed: Git deadline exceeded", "git took too long to answer.", true],
  ["worktree_missing: 2", "a's folder no longer exists", true],
  ["unsafe_path: x", "This file cannot be shown.", true],
] as const)("cho1k_each_refusal_has_its_own_words_and_retry_only_where_it_can_help %s", async (cause, words, retry) => {
  const { state } = await mount();
  const icon = await within(rowOf("a")).findByRole("button", { name: copy.changedFiles(1) });

  await settled();
  state.cause = cause;
  fireEvent.click(icon);
  take(await treeRow("own.ts"));
  const line = (await screen.findByText(new RegExp(words.replace(/[.']/g, ".")))).closest(".mounted-line");

  if (!(line instanceof HTMLElement)) throw new Error("no line");

  expect(within(line).queryAllByRole("button", { name: "Retry" }).length > 0).toBe(retry);
});
