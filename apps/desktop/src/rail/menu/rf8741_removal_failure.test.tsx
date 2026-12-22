import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { copy } from "../copy";
import { afterEach, expect, it } from "vitest";
import { agent, event } from "../../testing/nodes";
import { mountRail, railCallsTo, rowOf, settled } from "../railFixture";
import { gone, nextFrame, removeByKey } from "./u5991Harness";

afterEach(cleanup);

const LINE = "disk full";

const CAUSE = "branch moved";

const removedIds = new Set<string>();

const sent: { id: string; operation: string | undefined }[] = [];

const mountFailing = async () => {
  removedIds.clear();
  sent.length = 0;
  const mounted = await mountRail([agent("first", "done", "finished", { terminal_id: null, order: 0 }), agent("second", "done", "finished", { terminal_id: null, order: 1 })]);
  const tree = mounted.app.handlers["rail.tree"] ?? (() => []);
  mounted.app.handlers["rail.tree"] = async params => (await tree(params)).filter(node => !removedIds.has(node.id));

  mounted.app.handlers["rail.remove"] = ({ id, operation }) => {
    removedIds.add(id);
    sent.push({ id, operation: operation ?? undefined });

    return { removed: [], kept: [], deletion: { project: "p", id, operation: operation ?? "", restored: false } };
  };

  mounted.app.handlers["rail.deletion"] = () => null;
  await settled();

  return mounted;
};

const fail = (app: Awaited<ReturnType<typeof mountFailing>>["app"], operation: string, ids: string[]) => {
  for (const id of ids) removedIds.delete(id);
  app.emit({ name: "rail.changed", actor: { kind: "user", id: "user", parent: null } });
  app.emit(event({ name: "rail.removalFailed", data: { operation, ids, text: LINE, causes: ids.map(id => ({ id, step: "delete" as const, message: CAUSE })) } }));
};

const lines = () => document.querySelectorAll(".app-toasts .message-body");

const retryOf = (_name: string) => within(screen.getByRole("region", { name: "Updates" })).queryByRole("button", { name: copy.retry });

it("rf8741a_the_returned_row_shows_the_failure_line_once", async () => {
  const { app } = await mountFailing();
  removeByKey("first");
  await waitFor(() => expect(sent).toHaveLength(1));
  const operation = sent[0]?.operation ?? "";
  fail(app, operation, ["first"]);
  fail(app, operation, ["first"]);
  await waitFor(() => expect(retryOf("first")).not.toBeNull());
  expect(lines()).toHaveLength(1);
  expect(rowOf("first").querySelectorAll(".failure-line, .message-body")).toHaveLength(0);
});

it("rf8741c_retry_removes_only_the_failed_agent_again", async () => {
  const { app } = await mountFailing();
  removeByKey("first");
  await waitFor(() => expect(sent).toHaveLength(1));
  const first = sent[0];
  fail(app, first?.operation ?? "", ["first"]);
  await waitFor(() => expect(retryOf("first")).not.toBeNull());

  fireEvent.click(retryOf("first") ?? document.body);
  await nextFrame();
  expect(gone("first")).toBe(true);
  expect(gone("second")).toBe(false);
  await waitFor(() => expect(sent).toHaveLength(2));
  expect(sent[1]?.id).toBe("first");
  expect(sent[1]?.operation).not.toBe(first?.operation);
  expect(railCallsTo(app, "rail.removeSelection")).toEqual([]);

  fail(app, sent[1]?.operation ?? "", ["first"]);
  await waitFor(() => expect(retryOf("first")).not.toBeNull());
  expect(lines()).toHaveLength(1);
});

it("rm9142a_the_returned_row_opens_its_cause", async () => {
  const { app } = await mountFailing();
  removeByKey("first");
  await waitFor(() => expect(sent).toHaveLength(1));
  fail(app, sent[0]?.operation ?? "", ["first"]);
  await waitFor(() => expect(retryOf("first")).not.toBeNull());
  expect(document.body.textContent?.split(CAUSE).length).toBe(1);
  fireEvent.click(within(screen.getByRole("region", { name: "Updates" })).getByRole("button", { name: "Details" }));
  await waitFor(() => expect(screen.getAllByText(`delete: ${CAUSE}`)).toHaveLength(1));
});
