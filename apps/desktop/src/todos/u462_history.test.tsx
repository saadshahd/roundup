import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { History } from "@contracts/todo/History";
import { RpcError } from "../app/seam";
import { mountTodos, todo, todoCallsTo, todoEvent } from "./testHarness";

afterEach(cleanup);

const panel = () => screen.getByRole("complementary", { name: "Drawer" });

const open = async (mounted: Awaited<ReturnType<typeof mountTodos>>, id = 1) => {
  { const focusedRow = await screen.findByRole("button", { name: new RegExp(`^Idle #${id} `) }); focusedRow.focus(); fireEvent.keyDown(focusedRow, { key: "Enter", code: "Enter" }); }

  await within(panel()).findByRole("region", { name: "Activity" });
  fireEvent.click(await within(panel()).findByRole("button", { name: /^\d+ changes?$/ }));
  await within(panel()).findByText(/^Created |^Renamed |^Assigned /);
};

const disclose = async (mounted: Awaited<ReturnType<typeof mountTodos>>) => {
  await waitFor(() => expect(todoCallsTo(mounted.app, "todo.readHistory").length).toBeGreaterThan(0));
};

it("u462_only_the_open_drawer_requests_history", async () => {
  const m = await mountTodos([todo(1), todo(2)]);
  expect(todoCallsTo(m.app, "todo.getHistory")).toHaveLength(0);
  await open(m);
  expect(todoCallsTo(m.app, "todo.getHistory").map((call) => call.params)).toEqual([{ id: 1 }]);
  expect(todoCallsTo(m.app, "todo.get").map((call) => call.params)).toEqual([{ id: 1 }]);
});

it.each([false, true])("u462_live_history_keeps_edit_and_focus_previous_read_%s", async (prior) => {
  const m = await mountTodos([todo(1)]);

  if (prior) await m.app.rpc("todo.get", { id: 1 });
  await open(m); await disclose(m);
  fireEvent.dblClick(within(panel()).getByText("todo 1", { selector: ":not(.todo-breadcrumb-title)" }));
  const field = await within(panel()).findByRole<HTMLTextAreaElement>("textbox", { name: "Title" });
  fireEvent.input(field, { target: { value: "My unfinished edit" } }); field.focus();
  await m.app.rpc("todo.update", { id: 1, body: "Another Actor's change", title: null });
  m.app.emit(todoEvent("todo.updated", m.store.todos[0]!));
  await within(panel()).findByText(/^Wrote the body( · |$)/);
  expect(field.value).toBe("My unfinished edit");
  expect(document.activeElement).toBe(field);
});

it("u462_failed_fetch_does_not_consume_unread_changes", async () => {
  const m = await mountTodos([todo(1)]);
  const original = m.app.handlers["todo.getHistory"]!;
  m.app.handlers["todo.getHistory"] = () => Promise.reject(new RpcError(-32003, "History unavailable"));
  { const focusedRow = await screen.findByRole("button", { name: "Idle #1 todo 1" }); focusedRow.focus(); fireEvent.keyDown(focusedRow, { key: "Enter", code: "Enter" }); }

  await screen.findByText("History unavailable");
  expect(todoCallsTo(m.app, "todo.readHistory")).toHaveLength(0);
  fireEvent.dblClick(within(panel()).getByText("todo 1", { selector: ":not(.todo-breadcrumb-title)" }));
  const field = await within(panel()).findByLabelText("Title");
  await waitFor(() => expect(document.activeElement).toBe(field));
  m.app.handlers["todo.getHistory"] = original;
  fireEvent.click(screen.getByRole("button", { name: "Retry history" }));
  fireEvent.click(await within(panel()).findByRole("button", { name: /^\d+ changes?$/ }));
  await within(panel()).findByText(/^Created todo 1( · |$)/);
  await waitFor(() => expect(todoCallsTo(m.app, "todo.readHistory")).toHaveLength(1));
});

it("u462_stale_response_cannot_replace_selected_history", async () => {
  const m = await mountTodos([todo(1), todo(2)]);
  let answer!: (history: History) => void;
  m.app.handlers["todo.getHistory"] = () => new Promise((resolve) => { answer = resolve; });
  { const focusedRow = await screen.findByRole("button", { name: "Idle #1 todo 1" }); focusedRow.focus(); fireEvent.keyDown(focusedRow, { key: "Enter", code: "Enter" }); }

  await waitFor(() => expect(todoCallsTo(m.app, "todo.getHistory")).toHaveLength(1));
  m.connected.drawer.close();
  answer({ changes: [{ actor: null, changed_at: null, seq: 99, before: null, after: { title: "Stale", body: "", done: false, blockers: [], owner: null, priority: null } }], unread: 99 });
  await Promise.resolve();
  expect(todoCallsTo(m.app, "todo.readHistory")).toHaveLength(0);
  expect(panel().hasAttribute("inert")).toBe(true);
});


it("u462_closed_drawer_response_does_not_acknowledge_before_unmount", async () => {
  const m = await mountTodos([todo(1)], false);
  let answer!: (history: History) => void;
  m.app.handlers["todo.getHistory"] = () => new Promise((resolve) => { answer = resolve; });

  { const focusedRow = await screen.findByRole("button", { name: "Idle #1 todo 1" }); focusedRow.focus(); fireEvent.keyDown(focusedRow, { key: "Enter", code: "Enter" }); }

  await waitFor(() => expect(todoCallsTo(m.app, "todo.getHistory")).toHaveLength(1));
  m.connected.drawer.close();
  answer({ changes: [{ actor: null, changed_at: null, seq: 99, before: null, after: { title: "Stale", body: "", done: false, blockers: [], owner: null, priority: null } }], unread: 99 });
  await Promise.resolve();

  expect(todoCallsTo(m.app, "todo.readHistory")).toHaveLength(0);
  expect(panel().hasAttribute("inert")).toBe(true);
});


it("u462_live_refresh_does_not_acknowledge_changes_absent_from_opening", async () => {
  const m = await mountTodos([todo(1)]);
  await open(m); await disclose(m);
  await m.app.rpc("todo.update", { id: 1, body: "Arrived after opening", title: null });
  m.app.emit(todoEvent("todo.updated", m.store.todos[0]!));
  await within(panel()).findByText(/^Wrote the body( · |$)/);
  m.connected.drawer.close();
  await open(m);

  await waitFor(() => expect(todoCallsTo(m.app, "todo.readHistory").map(call => call.params)).toEqual([{ id: 1, through: 1 }, { id: 1, through: 2 }]));
});


it("u3728_failed_read_retries_without_consuming_unread", async () => {
  const m = await mountTodos([todo(1)]);
  const original = m.app.handlers["todo.readHistory"]!;
  m.app.handlers["todo.readHistory"] = () => Promise.reject(new RpcError(-32003, "Read unavailable"));
  await open(m);
  await screen.findByText("Read unavailable");
  expect(todoCallsTo(m.app, "todo.readHistory")).toHaveLength(1);
  m.app.handlers["todo.readHistory"] = original;
  fireEvent.click(screen.getByRole("button", { name: "Retry history" }));
  await waitFor(() => expect(todoCallsTo(m.app, "todo.readHistory")).toHaveLength(2));
  expect(todoCallsTo(m.app, "todo.readHistory")).toHaveLength(2);
});


it("u462_a_rename_keeps_its_history_line", async () => {
  const m = await mountTodos([todo(1)]);
  const values = { title: "todo 1", body: "", done: false, blockers: [], owner: null, priority: null };
  m.app.handlers["todo.getHistory"] = () => ({ unread: 1, changes: [
    { actor: null, changed_at: null, seq: 1, before: values,
      after: { ...values, title: "Plan the release" } },
  ] });
  await open(m); await disclose(m);
  const entries = [...panel().querySelectorAll("[data-change]")];
  expect(entries.some(entry => entry.textContent?.includes("Plan the release"))).toBe(true);
});

it("u3299a_history_copy_keeps_removed_owner_identity", async () => {
  const m = await mountTodos([todo(1)]);
  const values = { title: "todo 1", body: "/Users/authored/path", done: false, blockers: Array.of<number>(), owner: null, priority: null };
  const owner = { kind: "agent" as const, id: "removed-original-id", parent: null };
  const change = { actor: owner, changed_at: null, seq: 1, before: values, after: { ...values, owner }, handed: owner };
  m.app.handlers["todo.getHistory"] = () => ({ unread: null, changes: [change] });
  await open(m); await disclose(m);
  const copied: string[] = [];
  m.app.clipboardWrite = async (text: string) => { copied.push(text); };

  const history = within(panel()).getByRole("region", { name: "Activity" });
  fireEvent.click(within(history).getByRole("button", { name: "Copy" }));
  await waitFor(() => expect(copied).toHaveLength(1));
  expect(JSON.parse(copied[0]!).history.changes).toEqual([change]);
  expect(todoCallsTo(m.app, "todo.update")).toHaveLength(0);
});
