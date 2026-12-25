import { cleanup, fireEvent, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { OwnedChanges } from "@contracts/agent/OwnedChanges";
import { agent, event } from "../testing/nodes";
import { mountRail, rowOf, settled } from "../rail/railFixture";
import { diffsLoaded } from "./diffDraw";
import { COMPARISON, openFirstModule } from "./noteHarness";

afterEach(cleanup);

const STARTED: OwnedChanges = { groups: [{ repo: "/p", checkout: "/p", branch: "main", base: "since the Agent started", base_commit: "1111111", files: [{ path: "a.ts", status: "modified", line: 3, counts: { added: 1, removed: 1 }, blob: null }] }] };

const mountWith = () => mountRail([agent("a", "idle", "ready")], [], () => null, () => false, { pane: true }, [], { name: "p", path: "/p" }, app => { app.handlers["agent.ownedChanges"] = () => STARTED; });

const bash = (command: string) => event({ name: "agent.toolCall", data: { id: "a", call: { tool: "Bash", arguments: JSON.stringify({ command }), state: "done", started: 0 } } });

it("u8041c_a_git_command_through_a_non_writing_tool_re_reads_the_list", async () => {
  const { app } = await mountWith();
  const reads = () => app.calls.filter(call => call.method === "agent.ownedChanges").length;

  await settled();
  const first = reads();

  for (const [at, command] of ["ls -la && git status", "git commit -am x", "git checkout -b y", "git switch main", "git reset --hard HEAD~1", "git stash"].entries()) {
    app.emit(bash(command));
    await waitFor(() => expect(reads()).toBe(first + at + 1));
  }
});

it("u8041d_commit_through_bash_keeps_the_file_listed_with_its_lines", async () => {
  const { app } = await mountWith();

  app.handlers["agent.compareFile"] = ({ path }) => ({ ...COMPARISON, oldPath: path, newPath: path });
  const icon = await within(rowOf("a")).findByRole("button", { name: "1 changed file" });
  const before = app.calls.filter(call => call.method === "agent.ownedChanges").length;

  app.emit(bash("git commit -am done"));
  await waitFor(() => expect(app.calls.filter(call => call.method === "agent.ownedChanges").length).toBe(before + 1));
  await within(rowOf("a")).findByRole("button", { name: "1 changed file" });
  fireEvent.click(icon);
  await openFirstModule();
  await waitFor(() => expect(diffsLoaded()).toBe(true));
  const compares = app.calls.filter(call => call.method === "agent.compareFile");

  expect(compares.length).toBeGreaterThan(0);
  expect(compares.map(call => JSON.stringify(call.params).includes("\"group\""))).not.toContain(false);
});
