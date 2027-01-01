import { cleanup } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { agent, MINUTE } from "../testing/nodes";
import { attentionList } from "./attention";
import { mountRail, rowOf } from "./railFixture";

afterEach(cleanup);

const since = Date.now() - 12 * MINUTE;

it("asl15_an_asleep_row_reads_asleep_with_its_age", async () => {
  const { rail, connected } = await mountRail([
    agent("asleep", "idle", "any words", { terminal_id: null, can_resume: true, ended_by: "asleep", status: { kind: "idle", label: "any words", since, finished: "0" } }),
    agent("stopped", "done", "exited by signal: stopped by you", { terminal_id: null, ended_by: "user_stop", status: { kind: "done", label: "exited by signal: stopped by you", since, finished: "1" } }),
    agent("crashed", "error", "asleep", { terminal_id: null, ended_by: "host_died", status: { kind: "error", label: "asleep", since, finished: "0" } }),
    agent("finished", "done", "finished", { status: { kind: "done", label: "finished", since, finished: "1" } }),
  ]);

  const read = (name: string) => ({
    label: rowOf(name).getAttribute("aria-label"),
    mark: rowOf(name).querySelector(".row-state [role=img]")?.getAttribute("aria-label"),
    age: rowOf(name).querySelector(".row-age")?.textContent,
  });

  expect(read("asleep")).toEqual({ label: "asleep, Asleep", mark: "Idle, Asleep", age: "Asleep · 12m" });
  expect(read("stopped")).toEqual({ label: "stopped, exited by signal: stopped by you", mark: "Done, exited by signal: stopped by you", age: "12m" });
  expect(read("crashed")).toMatchObject({ label: "crashed, asleep", age: "12m" });
  expect(read("crashed").mark).toMatch(/^Error/);
  expect(read("finished")).toEqual({ label: "finished, finished", mark: "Done, finished", age: "12m" });

  expect(attentionList(rail.nodes, rail.terminals()).map(entry => entry.kind === "agent" ? entry.node.id : entry.terminal.id)).toEqual(["crashed"]);
  expect(connected.unseen.of("asleep")).toBe(false);
  expect(rowOf("asleep").querySelector(".unread-dot")).toBeNull();
});
