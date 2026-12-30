import { notesFor, type Notes } from "./notes";
import { createFakeApp, type FakeApp } from "../testing/fakeApp";
import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import type { Message } from "@contracts/message/Message";
import { RpcError } from "../app/seam";
import { message } from "../testing/centreFixture";
import { COMPARISON, noteList, openDiff, openFile, saveNote, beginNote, nextNote, openBatch, leaveNote } from "./noteHarness";

afterEach(() => { cleanup(); vi.restoreAllMocks(); localStorage.clear(); });

it("u2540c_one_message_contains_all_original_context", async () => {
  const { app } = await openDiff();
  await saveNote("  exact\ncomment <script>  ");
  await openFile("src/deep/b.ts");
  await saveNote("second");
  let accepted: unknown;
  app.handlers["message.send"] = params => { accepted = JSON.parse(params.body);

 return message(1, { to: params.to, body: params.body }); };

  fireEvent.click(within(screen.getByLabelText("Agent notes", { selector: "section" })).getByRole("button", { name: /Send notes:|Retry/ }));
  await waitFor(() => expect(app.calls.filter(call => call.method === "message.send")).toHaveLength(1));
  expect(app.calls.find(call => call.method === "message.send")?.params).toMatchObject({ to: "a", kind: "note", replyTo: null });
  expect(accepted).toMatchObject({ notes: [
    { "File:": { old: "src/a.ts", new: "src/a.ts" }, "Base:": "base-commit", "Content revisions:": { old: "old-revision", new: "new-revision" }, "Lines:": "new 1-1", "Selected source:": "after", "User comment:": "  exact\ncomment <script>  " },
    { "File:": { new: "src/deep/b.ts" }, "User comment:": "second" },
  ] });
});

it("u2540c_empty_batch_sends_nothing", async () => {
  const { app } = await openDiff();
  expect(screen.queryByRole("button", { name: /Send notes:|Retry/ })).toBeNull();
  expect(app.calls.filter(call => call.method === "message.send")).toHaveLength(0);
});

it("u2540c_acceptance_clears_only_the_submitted_batch", async () => {
  const { app } = await openDiff();
  await saveNote("submitted");
  let resolve!: (value: Message) => void;
  app.handlers["message.send"] = () => new Promise(done => { resolve = done; });
  const send = within(screen.getByLabelText("Agent notes", { selector: "section" })).getByRole("button", { name: /Send notes:|Retry/ });
  fireEvent.click(send);
  await waitFor(() => expect(app.calls.filter(call => call.method === "message.send")).toHaveLength(1));
  fireEvent.click(send);
  await saveNote("added meanwhile");
  resolve(message(1, { to: "a", status: "pending" }));
  await waitFor(() => expect(notesFor(app, "/p").list("a").map(note => note.text)).toEqual(["added meanwhile"]));
  expect(app.calls.filter(call => call.method === "message.send")).toHaveLength(1);
  await screen.findByLabelText("Sent 1 note to a");
});

it("u2540c_rejection_and_unknown_acceptance_preserve_notes", async () => {
  const { app } = await openDiff();
  const noteText = "keep";
  await saveNote(noteText);
  app.handlers["message.send"] = () => { throw new RpcError(-32003, "receiver ended"); };

  fireEvent.click(within(screen.getByLabelText("Agent notes", { selector: "section" })).getByRole("button", { name: /Send notes:|Retry/ }));
  await screen.findByText("receiver ended");
  expect(notesFor(app, "/p").list("a").map(note => note.text)).toEqual([noteText]);
  let body = "";
  app.handlers["message.send"] = params => { body = params.body; throw new Error("disconnected"); };

  await waitFor(() => expect(within(screen.getByLabelText("Agent notes", { selector: "section" })).getByRole("button", { name: /Send notes:|Retry/ }).matches("[aria-busy]")).toBe(false));
  fireEvent.click(within(screen.getByLabelText("Agent notes", { selector: "section" })).getByRole("button", { name: /Send notes:|Retry/ }));
  await screen.findByRole("button", { name: "Check Message history" });
  expect(screen.queryByRole("button", { name: /Send notes:|Retry/ })).toBeNull();
  expect(app.calls.filter(call => call.method === "message.send")).toHaveLength(2);
  app.handlers["message.list"] = () => [message(9, { from: { kind: "user", id: "you", parent: null }, to: "a", body, status: "pending" })];
  fireEvent.click(screen.getByRole("button", { name: "Check Message history" }));
  await waitFor(() => expect(noteList()).toBeNull());
  expect(app.calls.filter(call => call.method === "message.send")).toHaveLength(2);
});


const lineNote = (text: string) => ({ comparison: COMPARISON, side: "new" as const, start: 1, end: 1, source: "after", text });

const storeOf = (project = "/p", app = createFakeApp()) => {
  app.handlers["message.list"] = () => [];

  return { app, notes: notesFor(app, project) };
};

const texts = (notes: Notes) => notes.list("a").map(note => note.text);

const sends = (app: FakeApp) => app.calls.filter(call => call.method === "message.send");

const deferredSend = (app: FakeApp) => {
  const reply = Promise.withResolvers<Message>();
  app.handlers["message.send"] = () => reply.promise;

  return reply;
};

it.each(["failed", "acknowledged", "unknown"] as const)("u2773b_changes_settlement_preserves_other_revisions_%s", async outcome => {
  const { app, notes } = storeOf();
  await notes.save("a", lineNote("  revision A 🐝\n e\u0301  "));
  const reply = deferredSend(app);
  const sending = notes.send("a");
  await waitFor(() => expect(sends(app)).toHaveLength(1));
  await notes.save("a", lineNote("  revision B 🐝\n newer  "), notes.list("a")[0]!.id);

  if (outcome === "acknowledged") reply.resolve(message(1, { to: "a" }));
  else reply.reject(outcome === "failed" ? new RpcError(-32003, "refused A") : new Error("lost reply A"));
  await sending;
  expect(notes.state("a").kind).toBe(outcome === "acknowledged" ? "idle" : outcome);
  expect(notes.failure("a")).toBe(outcome === "failed" ? "refused A" : null);

  const reopened = storeOf();
  const submissions = () => reopened.notes.entries()[0]?.[1].submissions;
  expect(texts(reopened.notes)).toEqual(["  revision B 🐝\n newer  "]);
  expect(submissions()?.flatMap(submission => submission.notes.map(note => note.text))).toEqual(outcome === "acknowledged" ? [] : ["  revision A 🐝\n e\u0301  "]);

  if (outcome !== "acknowledged") await reopened.notes.discardSubmission("a", submissions()![0]!.revision);
  expect(submissions()).toEqual([]);
  expect(texts(storeOf().notes)).toEqual(["  revision B 🐝\n newer  "]);
  expect(sends(reopened.app)).toHaveLength(0);
});

it("u2773b_changes_pending_reload_reconciles_without_resending", async () => {
  const { app, view } = await openDiff();
  await saveNote("acknowledged remotely");
  let body = "";
  let acknowledge!: (value: Message) => void;
  app.handlers["message.send"] = params => { body = params.body;

 return new Promise(done => { acknowledge = done; }); };

  fireEvent.click(within(screen.getByLabelText("Agent notes", { selector: "section" })).getByRole("button", { name: /Send notes:|Retry/ }));
  await waitFor(() => expect(app.calls.filter(call => call.method === "message.send")).toHaveLength(1));
  view.unmount();
  const reopened = await openDiff();
  reopened.app.handlers["message.list"] = () => [message(42, { body, to: "a", from: { kind: "user", id: "you", parent: null } })];
  expect(screen.queryByRole("button", { name: /Send notes:|Retry/ })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Check Message history" }));
  await waitFor(() => expect(noteList()).toBeNull());
  expect(reopened.app.calls.filter(call => call.method === "message.send")).toHaveLength(0);
  acknowledge(message(42, { body, to: "a" }));
});


it("u2773b_changes_late_failure_stays_with_original_project", async () => {
  const { app, notes: original } = storeOf("/api");
  const { notes: other } = storeOf("/web", app);
  await original.save("a", lineNote("submitted A"));
  const reply = deferredSend(app);
  const sending = original.send("a");
  await waitFor(() => expect(sends(app)).toHaveLength(1));
  await original.save("a", lineNote("newer A"), original.list("a")[0]!.id);
  await other.save("a", lineNote("Project B exact 🐝"));
  reply.reject(new RpcError(-32003, "original Project refused"));
  await sending;

  expect(original.failure("a")).toBe("original Project refused");
  expect(texts(original)).toEqual(["newer A"]);
  expect(other.failure("a")).toBeNull();
  expect(texts(other)).toEqual(["Project B exact 🐝"]);
  expect(sends(app)).toHaveLength(1);
});


it("u2773e_changes_lost_history_baseline_never_authorizes_resend", async () => {
  const { app, view } = await openDiff();
  await saveNote("exact possibly accepted note");
  let body = "";
  let write: ReturnType<typeof vi.spyOn> | undefined;
  app.handlers["message.list"] = () => {
    write = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => { throw new Error("storage refused metadata"); });

    return [];
  };

  app.handlers["message.send"] = params => { body = params.body; throw new Error("lost accepted reply"); };

  const sending = vi.spyOn(notesFor(app, "/p"), "send");
  fireEvent.click(within(screen.getByLabelText("Agent notes", { selector: "section" })).getByRole("button", { name: /Send notes:|Retry/ }));
  await screen.findByRole("button", { name: "Check Message history" });
  await sending.mock.results[0]!.value;
  view.unmount();
  write?.mockRestore();
  const reopened = await openDiff();
  reopened.app.handlers["message.list"] = () => [message(42, { body, to: "a", from: { kind: "user", id: "you", parent: null } })];
  const retained = vi.spyOn(Storage.prototype, "setItem");
  fireEvent.click(screen.getByRole("button", { name: "Check Message history" }));
  await waitFor(() => expect(retained.mock.calls.some(([key]) => key === "roundup:drafts:/p")).toBe(true));
  expect(screen.queryByRole("button", { name: /Send notes:|Retry/ })).toBeNull();
  expect(notesFor(reopened.app, "/p").list("a").map(note => note.text)).toEqual(["exact possibly accepted note"]);
  expect(reopened.app.calls.filter(call => call.method === "message.send")).toHaveLength(0);
});

it("u2773b_changes_reconnect_failure_preserves_newer_revision", async () => {
  const older = "older connection revision A";
  const newer = "new connection revision B 🐝";
  const first = await openDiff();
  await beginNote();
  fireEvent.input(screen.getByLabelText("Note", { selector: "textarea" }), { target: { value: older } });
  fireEvent.click(within(screen.getByLabelText("Line note", { selector: "form" })).getByRole("button", { name: "Save" }));
  await openBatch();
  await screen.findByRole("button", { name: "Edit note 1" });
  await waitFor(() => { if (screen.queryByRole("textbox", { name: "Note" })) throw new Error("Note persistence is pending"); });
  let refuse!: (error: Error) => void;
  first.app.handlers["message.send"] = () => new Promise((_done, reject) => { refuse = reject; });
  fireEvent.click(within(screen.getByLabelText("Agent notes", { selector: "section" })).getByRole("button", { name: /Send notes:|Retry/ }));
  await waitFor(() => expect(first.app.calls.filter(call => call.method === "message.send")).toHaveLength(1));
  first.view.unmount();
  const next = await openDiff("/p", first.connected.drafts);
  const locked = notesFor(next.app, "/p").list("a")[0]!;
  await notesFor(next.app, "/p").save("a", { ...locked, text: newer }, locked.id);
  refuse(new RpcError(-32003, "original connection refused"));
  await screen.findByText("original connection refused");
  await openBatch();
  expect(screen.getAllByText(newer).length).toBeGreaterThan(0);
  expect(next.app.calls.filter(call => call.method === "message.send")).toHaveLength(0);
  fireEvent.click(screen.getByRole("button", { name: "Recover notes" }));
  const recovery = await screen.findByRole("dialog", { name: "Recover notes" });
  expect(recovery.textContent).toContain(older);
  expect(within(recovery).getAllByText(newer).length).toBeGreaterThan(0);
  next.view.unmount();
  await openDiff("/p", first.connected.drafts);
  await openBatch();
  expect(screen.getAllByText(newer).length).toBeGreaterThan(0);
});

it.each(["remove", "save", "dismiss", "other remove", "other save", "cancel edit"])("p3557c_failure_lifetime_note_batch: %s", async action => {
  const { app, notes } = storeOf();
  const exact = "  original e\u0301\n🐝  ";
  const unrelated = "  unrelated 🐝\n exact  ";
  await notes.save("a", lineNote(exact));
  app.handlers["message.send"] = () => { throw new RpcError(-32003, "recipient refused; edit or retry notes"); };

  await notes.send("a");
  await notes.save("a", lineNote(unrelated));
  const [first, second] = notes.list("a");
  notes.editForm("a", { revision: "unfinished", comparison: COMPARISON, replacing: null, side: "new", start: "1", end: "1", text: "  unfinished e\u0301\n🐝  ", selection: null });
  const edited = action === "other save" ? second! : first!;

  if (action === "dismiss") notes.dismiss("a");
  else if (action.endsWith("remove")) await notes.remove("a", action === "remove" ? first!.id : second!.id);
  else if (action.endsWith("save")) await notes.save("a", lineNote("  acknowledged replacement 🐝  "), edited.id);
  else {
    notes.editForm("a", { revision: "edit", comparison: COMPARISON, replacing: edited.id, side: "new", start: "1", end: "1", text: exact, selection: null });
    await notes.discardForm("a", "edit");
  }

  expect(notes.failure("a") !== null).toBe(action.startsWith("other") || action === "cancel edit");
  expect(notes.form("a", COMPARISON)?.text).toBe("  unfinished e\u0301\n🐝  ");
  expect(texts(notes)).toContain(action === "other save" ? "  acknowledged replacement 🐝  " : action === "other remove" ? exact : unrelated);
  expect(sends(app).map(call => call.params)).toEqual([expect.objectContaining({ to: "a", body: expect.stringContaining(exact.replaceAll("\n", "\\n")) })]);
});

it.each(["remove", "save", "dismiss"])("p3557c_failure_lifetime_note_batch_load: %s", async action => {
  const { app } = await openDiff();
  await saveNote("  original note e\u0301\n🐝  ");
  app.handlers["message.list"] = () => { throw new RpcError(-32003, "history refused; retry loading history"); };

  fireEvent.click(within(screen.getByLabelText("Agent notes", { selector: "section" })).getByRole("button", { name: /Send notes:|Retry/ }));
  await screen.findByText("history refused; retry loading history");

  await openBatch();

  if (action === "remove") fireEvent.click(screen.getByRole("button", { name: "Remove note 1" }));
  else if (action === "save") {
    await openBatch();
    fireEvent.click(screen.getByRole("button", { name: "Edit note 1" }));
    fireEvent.input(screen.getByLabelText("Note", { selector: "textarea" }), { target: { value: "  revised 🐝  " } });
    fireEvent.click(within(screen.getByLabelText("Line note", { selector: "form" })).getByRole("button", { name: "Save" }));
  } else fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
  expect(screen.queryByText("history refused; retry loading history") !== null).toBe(action !== "dismiss");
  expect(app.calls.filter(call => call.method === "message.send")).toHaveLength(0);
});

it.each(["dismiss", "remove", "save"])("p3557c_failure_lifetime_note_batch_retention: %s", async action => {
  const { app } = await openDiff();
  await saveNote("  original note e\u0301\n🐝  ");
  app.handlers["message.send"] = () => { throw new RpcError(-32003, "recipient refused; retry"); };

  fireEvent.click(within(screen.getByLabelText("Agent notes", { selector: "section" })).getByRole("button", { name: /Send notes:|Retry/ }));
  await screen.findByText("recipient refused; retry");
  const write = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => { throw new Error("disk refused"); });
  await beginNote();
  fireEvent.input(screen.getByLabelText("Note", { selector: "textarea" }), { target: { value: "  in memory e\u0301\n🐝  " } });

  await openBatch();

  if (action === "dismiss") fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
  else if (action === "remove") fireEvent.click(screen.getByRole("button", { name: "Remove note 1" }));
  else {
    leaveNote();
    await openBatch();
    fireEvent.click(screen.getByRole("button", { name: "Edit note 1" }));
    fireEvent.input(screen.getByLabelText("Note", { selector: "textarea" }), { target: { value: "  cannot retain save 🐝  " } });
    fireEvent.click(within(screen.getByLabelText("Line note", { selector: "form" })).getByRole("button", { name: "Save" }));
    await nextNote();
  }

  await waitFor(() => expect(notesFor(app, "/p").problem()).not.toBeNull());
  expect(screen.getByLabelText("Note", { selector: "textarea" })).toHaveProperty("value", "  in memory e\u0301\n🐝  ");
  expect(app.calls.filter(call => call.method === "message.send")).toHaveLength(1);
  write.mockRestore();
});

it.each(["same", "older"])("p3557c_failure_lifetime_note_batch_submission: %s", async selected => {
  const { app } = await openDiff();
  await saveNote("  older submission 🐝  ");
  app.handlers["message.send"] = () => { throw new RpcError(-32003, "old refusal; retry"); };

  fireEvent.click(within(screen.getByLabelText("Agent notes", { selector: "section" })).getByRole("button", { name: /Send notes:|Retry/ }));
  await screen.findByText("old refusal; retry");
  await openBatch();
  fireEvent.click(screen.getByRole("button", { name: "Remove note 1" }));
  await saveNote("  current submission e\u0301\n🐝  ");
  app.handlers["message.send"] = () => { throw new RpcError(-32003, "current refusal; retry"); };

  fireEvent.click(within(screen.getByLabelText("Agent notes", { selector: "section" })).getByRole("button", { name: /Send notes:|Retry/ }));
  await screen.findByText("current refusal; retry");
  await beginNote();
  fireEvent.input(screen.getByLabelText("Note", { selector: "textarea" }), { target: { value: "  unfinished e\u0301\n🐝  " } });
  fireEvent.click(screen.getByRole("button", { name: "Recover notes" }));
  const recovery = await screen.findByRole("dialog", { name: "Recover notes" });
  fireEvent.click(within(recovery).getAllByRole("button", { name: "Discard this submission" })[selected === "same" ? 1 : 0]!);
  await waitFor(() => expect(notesFor(app, "/p").entries().find(([id]) => id === "a")?.[1].submissions).toHaveLength(1));

  if (selected === "same") await waitFor(() => expect(notesFor(app, "/p").failure("a")).toBeNull());
  fireEvent.click(within(recovery).getByRole("button", { name: "Close" }));
  await beginNote();
  expect(screen.queryByText("current refusal; retry") !== null).toBe(selected === "older");
  expect(screen.getByLabelText("Note", { selector: "textarea" })).toHaveProperty("value", "  unfinished e\u0301\n🐝  ");
  expect(app.calls.filter(call => call.method === "message.send").map(call => call.params)).toEqual([expect.objectContaining({ to: "a" }), expect.objectContaining({ to: "a" })]);
});
