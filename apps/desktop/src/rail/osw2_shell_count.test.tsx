import { cleanup, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { agent, event } from "../testing/nodes";
import { mountRail, rowOf, settled } from "./railFixture";

afterEach(cleanup);

it("osw2_the_rail_shows_the_count_after_a_shell_call", async () => {
  let files = 0;

  const { app } = await mountRail([agent("a", "idle", "ready")], [], () => null, () => false, { pane: true }, [], { name: "p", path: "/p" }, fake => {
    fake.handlers["agent.ownedChanges"] = () => ({ groups: files === 0 ? [] : [{ repo: "/p", checkout: "/p", branch: "main", base: "main", base_commit: "1111111", files: Array.from({ length: files }, (_, at) => ({ path: `f${at}.ts`, status: "modified" as const, line: 1, counts: null, blob: null })) }] });
  });

  const reads = () => app.calls.filter(call => call.method === "agent.ownedChanges").length;
  const shell = (state: "running" | "done") => event({ name: "agent.toolCall", data: { id: "a", call: { tool: "Bash", arguments: JSON.stringify({ command: "sed -i s/a/b/ *.ts" }), state, started: 0 } } });

  await settled();
  const first = reads();

  files = 3;
  app.emit(shell("running"));
  await settled();
  expect(reads()).toBe(first);
  app.emit(shell("done"));
  await waitFor(() => expect(reads()).toBe(first + 1));
  await within(rowOf("a")).findByRole("button", { name: "3 changed files" });
});
