import { writerLine } from "./writer";
import { render, screen, waitFor } from "@solidjs/testing-library";
import { expect, it } from "vitest";
import { openShelf, openPad, padOf } from "../pads/padsFixture";
import { NoteView } from "../changes/NoteView";
import type { Note } from "../changes/notes";
import { SharingContext, sharingOf } from "./sharing";
import { todo } from "../todos/testHarness";
import { mountGuest, knockOf } from "./guestFixture";
import { mountApp } from "../testing/appFixture";

const by = (kind: "user" | "guest" | "agent", id: string, parent: string | null = null) => ({ kind, id, parent });

const accepted = { "share.open": () => knockOf({ state: "accepted" }) };

it("sh31_a_todo_names_its_writer", async () => {
  await mountGuest({ ...accepted, "todo.list": () => [todo(1, { title: "by sam", creator: by("guest", "sam", "Spec Checker") }), todo(2, { title: "mine", creator: by("guest", "alex") })] });
  await waitFor(() => expect(screen.getAllByText(/^@/, { selector: ".share-writer" }).map(each => each.textContent).sort()).toEqual(["@alex · just now", "@sam via Spec Checker"]));
});

it("sh31_an_unshared_workstream_shows_no_writer", async () => {
  await mountApp(fake => { fake.handlers["todo.list"] = () => [todo(1, { title: "by sam", creator: by("guest", "sam") })]; });
  await screen.findByText("by sam");
  expect(document.querySelector(".share-writer")).toBeNull();
});

it("sh31_a_pad_names_its_writer", async () => {
  const pad = { ...padOf("Plan", { kind: "user", id: "you", parent: null }, "text"), creator: by("guest", "sam") };
  const { app, connected } = await openShelf([pad]);
  await openPad("Plan", { connected, pads: [pad], sharing: sharingOf({ link: "rup://x", login: "alex", owner: "saadshahd", workstream: "Audit" }, app, () => connected, () => {}) });
  expect((await screen.findByText(/^@/, { selector: ".share-writer" })).textContent).toBe(writerLine(by("guest", "sam"), { own: false }));
});

it("sh31_a_message_names_its_writer", async () => {
  const note: Note = { id: 1, revision: "r", sent: 1, item: { kind: "module", name: "a.ts", title: "a.ts", blobs: {} }, text: "looks right" };
  const sharing = sharingOf({ link: "rup://x", login: "alex", owner: "saadshahd", workstream: "Audit" }, { writeClipboardText: async () => {} }, () => undefined, () => {});
  render(() => <SharingContext value={sharing}><NoteView note={note} status="sent" edit={() => {}} remove={() => {}} /></SharingContext>);
  expect(screen.getByText(/^@/, { selector: ".share-writer" }).textContent).toBe(writerLine(by("guest", "alex"), { own: true }));
});
