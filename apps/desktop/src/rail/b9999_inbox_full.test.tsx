import { cleanup, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { Message } from "@contracts/message/Message";
import { agent, workstream } from "../testing/nodes";
import { mountRail, rowOf } from "./railFixture";

afterEach(cleanup);

const pending = (id: number, to: string): Message => ({ id, from: { kind: "agent", id: "s", parent: null }, to, kind: "note", body: `m${id}`, replyTo: null, status: "pending", reason: null, at: 0 });

it("b9999_a_door_at_the_bound_shows_inbox_full", async () => {
  const first = pending(1, "w");
  const queued = [first, ...Array.from({ length: 31 }, (_, index) => pending(index + 2, "w"))];
  const { app } = await mountRail([workstream("w", { name: "steward" }), agent("a", "idle", "ok", { name: "helper" })], [], undefined, undefined, undefined, undefined, undefined, fake => { fake.handlers["message.list"] = ({ to }) => to === "w" ? queued : []; });

  await waitFor(() => expect(rowOf("steward").querySelector("[data-inbox-full]")).not.toBeNull());
  expect(rowOf("helper").querySelector("[data-inbox-full]")).toBeNull();

  app.emit({ name: "message.delivered", data: { ...first, status: "delivered" }, actor: { kind: "user", id: "you", parent: null } });
  await waitFor(() => expect(rowOf("steward").querySelector("[data-inbox-full]")).toBeNull());

  app.emit({ name: "message.sent", data: pending(33, "w"), actor: { kind: "agent", id: "s", parent: null } });
  await waitFor(() => expect(rowOf("steward").querySelector("[data-inbox-full]")).not.toBeNull());
});
