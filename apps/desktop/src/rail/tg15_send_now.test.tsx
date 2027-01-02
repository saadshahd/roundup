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

it("tg15_send_now_sends_the_held_message_and_the_card_says_what_follows", async () => {
  let stored = [
    message(1, { waiting: ON_YOUR_DRAFT }),
    message(2, { waiting: busy }),
  ];

  const { app } = await mountWaiting(
    () => stored,
    (id) => {
      const sent = found(stored, id);
      stored = stored.filter((m) => m.id !== id);

      return sent;
    },
  );

  const dialog = await openPopover();

  const send = await within(dialog).findByRole("button", {
    name: copy.unsentSendNow,
  });

  await within(dialog).findByText(copy.unsentTitle.text(2));
  fireEvent.click(send);

  await waitFor(() =>
    expect(railCallsTo(app, "message.sendNow")).toEqual([{ id: 1 }]),
  );
  await within(dialog).findByText(copy.unsentTitle.text(1));
});

it("tg15_a_refused_send_says_why_and_keeps_the_messages", async () => {
  const stored = [message(1, { waiting: ON_YOUR_DRAFT })];

  await mountWaiting(
    () => stored,
    () => {
      throw new Error("the store is busy");
    },
  );

  const dialog = await openPopover();

  await within(dialog).findByText(copy.unsentTitle.text(1));
  fireEvent.click(
    within(dialog).getByRole("button", { name: copy.unsentSendNow }),
  );

  await within(dialog).findByRole("alert");
  await within(dialog).findByText(copy.unsentTitle.text(1));
});

it("dcl1d_roundup_updates_are_only_counted", async () => {
  const stored = [
    message(1, {
      waiting: ON_YOUR_DRAFT,
      from: { kind: "ext", id: "rupd", parent: null },
    }),
    message(2, { waiting: busy }),
  ];

  await mountWaiting(
    () => stored,
    () => found(stored, 1),
  );

  const dialog = await openPopover();

  fireEvent.click(
    await within(dialog).findByRole("button", {
      name: copy.unsentFrom([copy.unsentYou], 1, 1),
    }),
  );
  expect(await within(dialog).findAllByRole("listitem")).toHaveLength(1);
});

it("ay38_send_now_that_writes_nothing_says_why", async () => {
  const unsent = message(1, { waiting: ON_YOUR_DRAFT });

  await mountWaiting(
    () => [unsent],
    () => unsent,
  );

  const dialog = await openPopover();

  fireEvent.click(await within(dialog).findByRole("button", { name: copy.unsentSendNow }));

  await within(dialog).findByText((text) => text.includes(copy.unsentNotSent(ON_YOUR_DRAFT)));
});
