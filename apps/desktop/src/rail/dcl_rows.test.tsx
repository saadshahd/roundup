import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { Message } from "@contracts/message/Message";
import { agent, door, workstream, doorOf } from "../testing/nodes";
import { copy } from "./copy";
import { mountRail, railCallsTo, rowOf } from "./railFixture";

afterEach(cleanup);

it("dcl1_failure_reaches_agent_row_and_a_folded_workstream_row", async () => {
  await mountRail([
    door("w", "idle", "ready", { name: "payments", workstream_state: "idle" }),
    agent("a", "idle", "ready", { parent: "w", name: "helper", unreachable: "inbox write failed" }),
  ]);

  // U6249d: an open Workstream adds nothing while its child's row shows the line.
  await waitFor(() => expect(rowOf("helper").querySelector(".rail-unreachable")).not.toBeNull());
  expect(rowOf("payments").querySelector(".rail-unreachable")).toBeNull();

  fireEvent.click(screen.getByRole("button", { name: "Collapse" }));
  await waitFor(() => expect(rowOf("payments").querySelector(".rail-unreachable")).not.toBeNull());
});

it("dcl1a_retry_requests_one_reconciliation_and_selects_nothing", async () => {
  const { app, rail } = await mountRail([
    door("w", "idle", "ready", { name: "payments", workstream_state: "idle" }),
    agent("a", "idle", "ready", { parent: "w", name: "helper", unreachable: "inbox write failed" }),
    agent("c", "idle", "ready", { parent: "w", name: "reader", unreachable: "transcript unreadable" }),
  ]);

  const before = rail.selected();

  fireEvent.click((await unsentActions("helper"))[0]!);
  await waitFor(() => expect(railCallsTo(app, "message.retryDelivery")).toEqual([{ id: "a" }]));
  expect(rail.selected()).toBe(before);

  // An unreadable transcript opens the Agent and asks for no pass.
  fireEvent.click((await unsentActions("reader"))[0]!);
  expect(rail.selected()).toBe("c");
  expect(railCallsTo(app, "message.retryDelivery")).toHaveLength(1);

  // The folded Workstream row shows the same action for the same Agent.
  fireEvent.click(screen.getByRole("button", { name: "Collapse" }));
  fireEvent.click((await unsentActions("payments"))[0]!);
  await waitFor(() => expect(railCallsTo(app, "message.retryDelivery")).toHaveLength(2));
});

it("dcl2_permission_action_opens_requesting_terminal", async () => {
  const { rail } = await mountRail([
    door("w", "idle", "ready", { name: "payments", workstream_state: "needs-you" }),
    agent("a", "working", "busy", { parent: "w", name: "busy" }),
    agent("b", "needs-you", "permission", { parent: "w", name: "asker", terminal_id: "t-b" }),
  ]);

  fireEvent.click(rowOf("asker"));

  expect(rail.selected()).toBe("b");
  expect(doorOf(rail.nodes.find(node => node.id === "b"))?.terminal_id).toBe("t-b");

  fireEvent.click(screen.getByRole("button", { name: "Collapse" }));
  await waitFor(() => expect(rowOf("payments").dataset.kind).toBe("needs-you"));
});

it("u10290b_an_unfolded_workstream_shows_only_its_own_kind", async () => {
  await mountRail([
    door("w", "idle", "ready", { name: "payments", workstream_state: "needs-you" }),
    agent("b", "needs-you", "permission", { parent: "w", name: "asker", terminal_id: "t-b" }),
  ]);

  expect(rowOf("payments").dataset.kind).toBe("idle");
  expect(rowOf("asker").dataset.kind).toBe("needs-you");
});

it("u10290c_a_folded_workstream_rolls_up_child_needs_you", async () => {
  await mountRail([
    door("w", "idle", "ready", { name: "payments", workstream_state: "needs-you" }),
    agent("b", "needs-you", "permission", { parent: "w", name: "asker", terminal_id: "t-b" }),
  ]);

  fireEvent.click(screen.getByRole("button", { name: "Collapse" }));

  await waitFor(() => expect(rowOf("payments").dataset.kind).toBe("needs-you"));
});

it("dcl8_row_start_and_waiting_count_follow_stored_backlog", async () => {
  const { app } = await mountRail([workstream("w", { name: "payments", waiting: 2 })]);

  expect((rowOf("payments").querySelector(".row-state [role=img]")?.getAttribute("aria-label") ?? "")).toContain("2 waiting");

  fireEvent.click(rowOf("payments").querySelector("button[aria-label=Start]")!);

  await waitFor(() => expect(railCallsTo(app, "rail.startDoor")).toEqual([{ id: "w" }]));
});

it("u6248c_waiting_row_has_no_button", async () => {
  const { app } = await mountRail([
    agent("w", "blocked", "Claude is overloaded", { name: "waiting", resume: { at: Date.UTC(2026, 10, 5, 14, 5) } }),
    agent("x", "error", "Claude is overloaded; wait, then send a message to retry.", { name: "spent", resume: { at: null } }),
  ]);

  expect((rowOf("waiting").querySelector(".row-state [role=img]")?.getAttribute("aria-label") ?? "")).toContain("overloaded");
  expect(rowOf("waiting").querySelector(".rail-resume")).toBeNull();

  const resume = rowOf("spent").querySelector<HTMLButtonElement>("button.rail-resume")!;
  expect(resume.getAttribute("aria-label")).toBe(copy.resumeAgent("spent"));
  expect(rowOf("spent").querySelector("[data-failure], .message-body")).toBeNull();
  fireEvent.click(resume);
  await waitFor(() => expect(railCallsTo(app, "message.send")).toHaveLength(1));
  expect(railCallsTo(app, "message.send")[0]).toMatchObject({ to: "x", kind: "note" });
});

it("ise8838c_the_row_shows_an_idle_end", async () => {
  await mountRail([agent("a", "done", "exited by signal: ended by idleness", { name: "job" })]);

  expect(rowOf("job").querySelector("[aria-label='Done, Ended by idleness']")).not.toBeNull();
  expect(rowOf("job").getAttribute("aria-label")).toBe("job, Ended by idleness");
});

const pending = (id: number, from: Message["from"]): Message => ({ id, from, to: "a", kind: "note", body: `m${id}`, replyTo: null, status: "pending", reason: null, at: 0 });

const unsentActions = async (row: string) => {
  const trigger = await waitFor(() => {
    const found = rowOf(row).querySelector<HTMLButtonElement>("button.rail-unreachable");

    if (!found) throw new Error(`no unsent action on ${row}`);

    return found;
  });

  if (trigger.getAttribute("aria-expanded") !== "true") fireEvent.click(trigger);

  return waitFor(() => {
    const buttons = within(screen.getByRole("dialog")).getAllByRole("button");

    if (buttons.length === 0) throw new Error("the popover holds no action");

    return buttons;
  });
};

it("dcl1b_mark_done_on_a_note_typed_once_offers_no_retry_and_drops_the_unsent", async () => {
  const { app } = await mountRail([
    door("w", "idle", "ready", { name: "payments", workstream_state: "idle" }),
    agent("a", "idle", "ready", { parent: "w", name: "ghost", unreachable: "typed once, never confirmed" }),
  ], [], undefined, undefined, {}, [], undefined, fake => {
    fake.handlers["message.list"] = () => [pending(1, { kind: "user", id: "you", parent: null }), pending(2, { kind: "ext", id: "hook", parent: null })];
    fake.handlers["message.dropUnsent"] = () => [];
  });

  const actions = await unsentActions("ghost");

  expect(actions).toHaveLength(1);
  fireEvent.click(actions[0]!);
  await waitFor(() => expect(railCallsTo(app, "message.dropUnsent")).toEqual([{ id: "a" }]));
  expect(railCallsTo(app, "message.list")).toContainEqual({ to: "a", status: "pending" });
  expect(railCallsTo(app, "message.retryDelivery")).toHaveLength(0);
});

it("dcl1b_retry_hides_after_two_retries_leave_the_same_cause", async () => {
  const { app } = await mountRail([
    door("w", "idle", "ready", { name: "payments", workstream_state: "idle" }),
    agent("a", "idle", "ready", { parent: "w", name: "helper", unreachable: "inbox write failed" }),
  ], [], undefined, undefined, {}, [], undefined, fake => {
    fake.handlers["message.list"] = () => [];
    fake.handlers["message.retryDelivery"] = () => null;
  });

  for (const n of [1, 2]) {
    fireEvent.click((await unsentActions("helper"))[0]!);
    await waitFor(() => expect(railCallsTo(app, "message.retryDelivery")).toHaveLength(n));
  }

  await waitFor(async () => expect(await unsentActions("helper")).toHaveLength(1));
});
