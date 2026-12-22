import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { answerQuestion, questionDialog } from "../shelf/bulkQuestionHarness";
import { agent, workstream } from "../testing/nodes";
import { mountRail, railCallsTo, rowOf } from "../rail/railFixture";
import type { ProjectCalls } from "../app/seam";
import { serveActions } from "./actions";

const answerRun = async (run: { name: string; args: { key: string; value: string }[] }) => {
  let answer: Parameters<NonNullable<ProjectCalls["serveActions"]>>[0] | undefined;
  await serveActions({ serveActions: async handler => { answer = handler; } });
  const { jsonrpc: _jsonrpc, id, ...rest } = await answer!({ id: 7, method: "action.run", params: run });
  expect(id).toBe(7);

  return rest;
};

afterEach(cleanup);

const CMD_BACKSPACE = { key: "Backspace", code: "Backspace", metaKey: true, shiftKey: true };

/** An Agent's removal asks nothing, so the row that confirms is a Workstream whose running child stays. */
const mount = async () => {
  const mounted = await mountRail([workstream("a"), agent("child", "working", "busy", { parent: "a" }), agent("b", "idle", "x", { order: 1 })]);
  mounted.app.handlers["rail.remove"] = () => null;
  mounted.rail.select("a");
  rowOf("a").focus();

  return mounted;
};

it("na10_run_keeps_confirm_and_undo_of_the_key", async () => {
  const keyed = await mount();
  fireEvent.keyDown(rowOf("a"), CMD_BACKSPACE);
  const keyTitle = (await questionDialog()).title;
  expect(railCallsTo(keyed.app, "rail.remove")).toEqual([]);
  await answerQuestion(true);
  await waitFor(() => expect(railCallsTo(keyed.app, "rail.remove")).toEqual([{ id: "a" }]));
  const keyCalls = railCallsTo(keyed.app, "rail.remove");
  cleanup();

  const relayed = await mount();
  expect(await answerRun({ name: "rail.remove", args: [] })).toEqual({ result: { status: "awaiting" } });
  expect((await questionDialog()).title).toBe(keyTitle);
  expect(railCallsTo(relayed.app, "rail.remove")).toEqual([]);
  await answerQuestion(true);
  await waitFor(() => expect(railCallsTo(relayed.app, "rail.remove")).toEqual(keyCalls));
});

it("na10_an_argument_cannot_carry_a_confirmation", async () => {
  const { app } = await mount();
  expect(await answerRun({ name: "rail.remove", args: [{ key: "confirm", value: "true" }] })).toMatchObject({ error: { code: -32602, message: expect.stringContaining("confirm") } });
  expect(railCallsTo(app, "rail.remove")).toEqual([]);
});
