import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import {afterEach, expect, it } from "vitest";
import { createFakeApp } from "../../testing/fakeApp";
import { goesLine, judgeRemoval, removalQuestion } from "./removal";
import { todo } from "../../todos/testHarness";
import { padOf } from "../../pads/padsFixture";
import { RpcError } from "../../app/seam";
import { agent, event, info, workstream } from "../../testing/nodes";
import { mountRail, railCallsTo, rowOf, settled } from "../railFixture";

afterEach(cleanup);

const reread = async (app: ReturnType<typeof createFakeApp>) => {
  const reads = () => app.calls.filter(call => call.method === "todo.list" || call.method === "pad.list").length;
  const before = reads();

  app.emit(event({ name: "todo.updated", data: todo(1) }));
  app.emit(event({ name: "pad.changed", data: { name: "notes" } }));
  await waitFor(() => expect(reads()).toBeGreaterThanOrEqual(before + 2));
  await settled();
};

it("rte1c_the_question_names_running_agents_and_open_todos_and_remove_takes_everything", async () => {
  const { app } = await mountRail([workstream("chosen"), agent("running", "working", "busy", { parent: "chosen" })], [info("live-shell", { owner: "chosen" })]);
  app.handlers["todo.list"] = () => [todo(1, { home: "chosen" })];
  await reread(app);
  fireEvent.contextMenu(rowOf("chosen"));
  await app.pickMenu("Remove");
  await waitFor(() => expect(app.questions).toHaveLength(1));
  expect(app.questions[0]).toMatchObject({ okLabel: "Remove", cancelLabel: "Keep" });
  expect(app.questions[0]!.message).toContain("running");
  expect(app.questions[0]!.message).toContain("1 open Todo");
  expect(app.removalQuestions).toEqual([]);
  expect(railCallsTo(app, "rail.remove")).toEqual([]);
  app.answerQuestion!(true);
  await waitFor(() => expect(railCallsTo(app, "rail.remove")).toEqual([{ id: "chosen" }]));
});

it("u4601_the_native_request_uses_the_plan", async () => {
  const { app } = await mountRail([
    workstream("chosen"),
    agent("running", "working", "busy", { parent: "chosen" }),
    agent("dirty", "done", "finished", { parent: "chosen", worktree: { path: "/p/dirty", branch: "dirty", adopted: false, base: "main" } }),
    agent("ahead", "done", "finished", { parent: "chosen", worktree: { path: "/p/ahead", branch: "ahead", adopted: false, base: "main" } }),
  ], [info("live-shell", { owner: "chosen" })]);

  app.handlers["todo.list"] = () => [todo(1, { home: "chosen" })];
  app.handlers["pad.list"] = () => [{ ...padOf("notes", { kind: "agent", id: "running", parent: null }), home: "chosen" }];
  await reread(app);
  fireEvent.contextMenu(rowOf("chosen"));
  await app.pickMenu("Remove");
  await waitFor(() => expect(app.questions).toHaveLength(1));
  const plan = await judgeRemoval(app, await app.rpc("rail.tree", null), "chosen");
  expect(app.questions[0]).toMatchObject(removalQuestion(plan, "chosen"));
  expect(railCallsTo(app, "rail.remove")).toEqual([]);
});

it("u4461_cancel_and_escape_call_nothing", async () => {
  const { app } = await mountRail([workstream("chosen"), agent("running", "working", "busy", { parent: "chosen" })], [info("live-shell", { owner: "chosen" })]);
  fireEvent.contextMenu(rowOf("chosen"));
  await app.pickMenu("Remove");
  await waitFor(() => expect(app.answerQuestion).toBeTypeOf("function"));
  app.answerQuestion!(false);
  await waitFor(() => expect(document.activeElement).toBe(rowOf("chosen")));
  expect(railCallsTo(app, "rail.remove")).toEqual([]);
});

it("u4461_a_failed_removal_shows_the_message", async () => {
  const { app } = await mountRail([workstream("chosen"), agent("running", "working", "busy", { parent: "chosen" })], [info("live-shell", { owner: "chosen" })]);
  app.handlers["rail.remove"] = () => { throw new RpcError(-32003, "Cannot remove: stop the process and retry"); };

  fireEvent.contextMenu(rowOf("chosen"));
  await app.pickMenu("Remove");
  await waitFor(() => expect(app.answerQuestion).toBeTypeOf("function"));
  app.answerQuestion!(true);
  await screen.findByText("Cannot remove: stop the process and retry");
  expect(rowOf("chosen")).toBeTruthy();
});

it("u4461_a_failed_native_question_authorizes_nothing_and_asks_in_the_app", async () => {
  const { app } = await mountRail([workstream("chosen"), agent("running", "working", "busy", { parent: "chosen" })], [info("live-shell", { owner: "chosen" })]);
  app.questionFailure = new RpcError(-32603, "Alert unavailable; retry");
  fireEvent.contextMenu(rowOf("chosen"));
  await app.pickMenu("Remove");
  const keep = await screen.findByRole("button", { name: "Keep" });
  expect(railCallsTo(app, "rail.remove")).toEqual([]);
  fireEvent.click(keep);
  await waitFor(() => expect(document.activeElement).toBe(rowOf("chosen")));
  expect(railCallsTo(app, "rail.remove")).toEqual([]);
});

it.each([
  { agents: [], done: 0, open: 0, expected: "Goes: workstream" },
  { agents: [agent("new-agent", "working", "busy", { parent: "workstream" })], done: 1, open: 1, expected: "Goes: workstream, new-agent, 1 open Todo, 1 done Todo" },
  { agents: [agent("finished", "done", "finished", { parent: "workstream" }), agent("alpha", "working", "busy", { parent: "workstream" })], done: 2, open: 3, expected: "Goes: workstream, finished, alpha, 3 open Todos, 2 done Todos" },
])("rte1c_the_goes_line_lists_everything_below_%#", async fixture => {
  const app = createFakeApp();
  app.handlers["todo.list"] = () => Array.from({ length: fixture.done + fixture.open }, (_, index) => todo(index + 1, { home: "workstream", done: index < fixture.done }));
  const plan = await judgeRemoval(app, [workstream("workstream", { terminal_id: "live-shell" }), ...fixture.agents], "workstream");
  expect(removalQuestion(plan, "workstream")).toEqual({ title: "Remove “workstream”?", message: fixture.expected, okLabel: "Remove", cancelLabel: "Keep" });
});

it.each([1, 2])("u4601_pad_counts_use_singular_and_plural_%s", async count => {
  const app = createFakeApp();
  app.handlers["pad.list"] = () => Array.from({ length: count }, (_, index) => ({ ...padOf(`notes-${index}`, { kind: "user", id: "you", parent: null }), home: "chosen" }));
  const plan = await judgeRemoval(app, [workstream("chosen")], "chosen");
  expect(goesLine(plan, "chosen")).toBe(count === 1 ? "Goes: chosen, 1 Pad" : "Goes: chosen, 2 Pads");
});

it.each(["pad.list", "todo.list"] as const)("u5301a_a_failed_pad_or_todo_read_opens_the_confirm_naming_it_%s", async method => {
  const { app } = await mountRail([workstream("chosen"), agent("running", "working", "busy", { parent: "chosen" })], [info("live-shell", { owner: "chosen" })]);
  app.handlers["rail.remove"] = () => ({ removed: [], kept: [] });
  app.handlers[method] = () => { throw new RpcError(-32603, `no reply to ${method} within 5s`); };

  await reread(app);
  fireEvent.contextMenu(rowOf("chosen"));
  await app.pickMenu("Remove");
  await waitFor(() => expect(app.questions).toHaveLength(1));

  const unread = method === "pad.list" ? "Pads could not be read." : "Todos could not be read.";
  expect(app.questions[0]!.message.split("\n")).toContain(unread);
  expect(app.questions[0]!.message).not.toMatch(/\b0 /);
  expect(railCallsTo(app, "rail.remove")).toEqual([]);
  app.answerQuestion!(true);
  await waitFor(() => expect(railCallsTo(app, "rail.remove")).toEqual([{ id: "chosen" }]));
});
