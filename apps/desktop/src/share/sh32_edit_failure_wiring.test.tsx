import { fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { expect, it } from "vitest";
import { RpcError } from "../app/seam";
import { todo } from "../todos/testHarness";
import { openPad, openShelf, padOf } from "../pads/padsFixture";
import { sharingOf } from "./sharing";
import { mountGuest, knockOf } from "./guestFixture";
import { copy } from "./copy";

const unreachable = "saadshahd's Mac is unreachable (asleep or offline)";

const failingRename = async () => {
  const guest = await mountGuest({
    "share.open": () => knockOf({ state: "accepted" }),
    "todo.list": () => [todo(1, { title: "plan" })],
    "todo.getHistory": () => ({ changes: [], unread: null }),
    "share.edit": () => { throw new RpcError(-32603, unreachable); },
  });

  const row = await screen.findByRole("button", { name: /plan/ });
  row.focus();
  fireEvent.keyDown(row, { key: "F2" });
  const field = await screen.findByLabelText<HTMLInputElement>("Name");

  await waitFor(() => expect(field.getAttribute("aria-busy")).not.toBe("true"));

  fireEvent.input(field, { target: { value: "renamed" } });
  fireEvent.keyDown(field, { key: "Enter" });

  return guest;
};

it("sh32_a_failed_guest_edit_shows_the_cause_beside_the_field", async () => {
  const { params } = await failingRename();
  const failure = await screen.findByText(copy.unreachableUnsaved(copy.ownersMac("saadshahd")), { selector: ".share-failure span" });
  expect(failure).toBeTruthy();
  expect(screen.getByText(copy.copyText)).toBeTruthy();
  expect(params("share.edit")).toMatchObject({ link: "rup://x", method: "todo.update", params: { id: 1, title: "renamed" } });
});

it("sh32_a_failed_copy_raises_the_toast", async () => {
  const { app } = await failingRename();
  app.writeClipboardText = async () => { throw new Error("clipboard denied"); };

  fireEvent.click(await screen.findByText(copy.copyText));
  await waitFor(() => expect(screen.getByText(/clipboard denied/)).toBeTruthy());
});

it("sh32_a_failed_guest_pad_edit_keeps_the_text_and_shows_the_cause", async () => {
  const pad = padOf("Plan", { kind: "user", id: "you", parent: null }, "");
  const { app, connected } = await openShelf([pad]);
  app.handlers["share.edit"] = () => { throw new RpcError(-32603, unreachable); };

  const sharing = sharingOf({ link: "rup://x", login: "alex", owner: "saadshahd", workstream: "Audit" }, app, () => connected, () => {});
  const field = await openPad("Plan", { connected, pads: [pad], sharing });
  fireEvent.input(field, { target: { value: "my edit" } });
  fireEvent.focusOut(field);
  await screen.findByText(copy.unreachableUnsaved(copy.ownersMac("saadshahd")), { selector: ".share-failure span" });
  expect(field.value).toBe("my edit");
  expect(app.calls.filter(call => call.method === "pad.write")).toEqual([]);
});
