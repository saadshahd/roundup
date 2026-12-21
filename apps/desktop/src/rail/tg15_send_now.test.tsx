import {
  cleanup,
  fireEvent,
  screen,
  waitFor,
  within,
} from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { Message } from "@contracts/message/Message";
import { agent, door } from "../testing/nodes";
import { copy } from "./copy";
import { mountRail, railCallsTo, rowOf } from "./railFixture";

afterEach(cleanup);

const message = (id: number, over: Partial<Message> = {}): Message => ({
  id,
  from: { kind: "user", id: "you", parent: null },
  to: "a",
  kind: "note",
  body: `m${id}`,
  replyTo: null,
  status: "pending",
  reason: null,
  at: 0,
  ...over,
});

const found = (messages: readonly Message[], id: number) => {
  const message = messages.find((m) => m.id === id);

  if (!message) throw new Error(`no Message ${id}`);

  return message;
};

const at = <T,>(items: readonly T[], index: number) => {
  const item = items[index];

  if (item === undefined) throw new Error(`no item ${index}`);

  return item;
};

const ON_YOUR_DRAFT = "waiting on your draft in the receiver's Terminal";

const busy = "the receiver is busy; written when it is idle";

const mountWaiting = (
  messages: () => Message[],
  sendNow: (id: number) => Message,
) =>
  mountRail(
    [
      door("w", "idle", "ready", {
        name: "payments",
        workstream_state: "idle",
      }),
      agent("a", "idle", "ready", {
        parent: "w",
        name: "typist",
        unreachable: ON_YOUR_DRAFT,
      }),
    ],
    [],
    undefined,
    undefined,
    {},
    [],
    undefined,
    (fake) => {
      fake.handlers["message.list"] = () =>
        messages().filter((m) => m.status === "pending");
      fake.handlers["message.get"] = ({ id }) => found(messages(), id);
      fake.handlers["message.sendNow"] = ({ id }) => sendNow(id);
    },
  );

const openPopover = async () => {
  const trigger = await waitFor(() => {
    const found = rowOf("typist").querySelector<HTMLButtonElement>(
      "button.rail-unreachable",
    );

    if (!found) throw new Error("no unsent action on typist");

    return found;
  });

  fireEvent.click(trigger);

  return waitFor(() => screen.getByRole("dialog"));
};

it("tg15_send_now_types_only_the_message_on_the_draft_and_keeps_its_row_delivered", async () => {
  let stored = [
    message(1, { waiting: ON_YOUR_DRAFT }),
    message(2, { waiting: busy }),
  ];

  const { app } = await mountWaiting(
    () => stored,
    (id) => {
      stored = stored.map((m) =>
        m.id === id ? { ...m, status: "delivered", waiting: null } : m,
      );

      return found(stored, id);
    },
  );

  const dialog = await openPopover();

  const rows = await waitFor(() => {
    const found = within(dialog).getAllByRole("listitem");

    expect(found).toHaveLength(2);

    return found;
  });

  const send = within(dialog).getAllByRole("button", {
    name: copy.unsentSendNow,
  });

  expect(send).toHaveLength(1);
  expect(
    within(at(rows, 1)).queryByRole("button", { name: copy.unsentSendNow }),
  ).toBeNull();
  expect(
    within(dialog).queryByRole("button", {
      name: new RegExp(copy.retryUnreachable()),
    }),
  ).toBeNull();

  fireEvent.click(at(send, 0));

  await waitFor(() =>
    expect(railCallsTo(app, "message.sendNow")).toEqual([{ id: 1 }]),
  );
  await waitFor(() =>
    expect(
      within(dialog).queryByRole("button", { name: copy.unsentSendNow }),
    ).toBeNull(),
  );
  await waitFor(() =>
    expect(railCallsTo(app, "message.get")).toEqual([{ id: 1 }]),
  );
  await new Promise((settle) => setTimeout(settle, 0));
  expect(within(dialog).getAllByRole("listitem")).toHaveLength(2);
  expect(railCallsTo(app, "message.sendNow")).toHaveLength(1);
});

it("tg16_only_a_retyped_message_carries_the_resent_chip_in_its_head", async () => {
  const stored = [
    message(1, {
      waiting: "typed; waiting for the receiver to start its turn",
      resent: true,
    }),
    message(2, { waiting: busy }),
  ];

  await mountWaiting(
    () => stored,
    () => found(stored, 1),
  );

  const dialog = await openPopover();

  const rows = await waitFor(() => {
    const found = within(dialog).getAllByRole("listitem");

    expect(found).toHaveLength(2);

    return found;
  });

  expect(at(rows, 0).querySelector(".rail-unsent-head")?.textContent).toContain(
    copy.unsentResent,
  );
  expect(at(rows, 1).textContent).not.toContain(copy.unsentResent);
});
