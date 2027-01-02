import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import { VirtualizedFileDiff } from "@pierre/diffs";
import { copy } from "./copy";
import type { OwnedChanges } from "@contracts/agent/OwnedChanges";
import { agent, event, mode, node, NOW, workstream } from "../testing/nodes";
import { connectProject, ConnectedProjectContext } from "../state/connectedProject";
import { message } from "../testing/centreFixture";
import { createFakeApp } from "../testing/fakeApp";
import { ToastHost } from "../testing/toastHost";
import { ChangesView } from "./ChangesView";
import { WorktreeControl } from "./WorktreeControl";
import { mountRail, rowOf, settled } from "../rail/railFixture";
import { captureActions } from "../keys/registry";
import { COMPARISON, openBatch, treeRow } from "./noteHarness";
import { gatheredNotes, lineAnnotations, outdated } from "./diffDraw";

// eslint-disable-next-line anti-slop/no-module-mocking
vi.mock("@pierre/diffs", { spy: true });

afterEach(() => { cleanup(); vi.clearAllMocks(); localStorage.clear(); });

const file = (path: string, parts: { checkout: string; agents: string[]; before: string; after: string }[]) => ({ path, status: "modified" as const, line: 1, counts: { added: 22, removed: 0 }, blob: null, parts: parts.map(part => ({ ...part, counts: null })) });

const SHARED = [
  { checkout: "/w/a", agents: ["a"], before: "b1", after: "a1" },
  { checkout: "/w/b", agents: ["b"], before: "b2", after: "a2" },
];

const RECORD: OwnedChanges = { groups: [{ repo: "/p", checkout: "/p", branch: "main", base: "main", base_commit: "1111111", files: [file("shared.ts", SHARED)] }] };

const TREE = () => [workstream("ws", { name: "Release" }), agent("a", "idle", "ready", { parent: "ws", name: "Ann" }), agent("b", "idle", "ready", { parent: "ws", name: "Bo" }), node("g", { kind: "group" }), mode("m", "Do it", { parent: "ws" })];

const mountWith = (owned: (id: string) => OwnedChanges) => mountRail(TREE(), [], () => null, () => false, { pane: true }, [], { name: "p", path: "/p" }, app => {
  app.handlers["agent.ownedChanges"] = ({ id }) => owned(id);
  app.handlers["agent.compareFile"] = ({ path }) => ({ ...COMPARISON, oldPath: path, newPath: path });
});

const sent = (app: { calls: { method: string; params?: unknown }[] }, method: string) => app.calls.filter(call => call.method === method).map(call => call.params);

it("whc4a_the_workstream_row_shows_one_changes_icon_that_opens_the_record", async () => {
  const { app } = await mountWith(id => id === "ws" ? RECORD : { groups: [] });

  const press = await within(rowOf("Release")).findByRole("button", { name: "1 changed file" });

  expect(press.textContent).toBe("");
  fireEvent.click(press);
  await screen.findByRole("region", { name: "Changes: Release" });
  await treeRow("shared.ts");
  expect(within(rowOf("Ann")).queryByRole("button", { name: /changed file/ })).toBeNull();
  expect(sent(app, "agent.ownedChanges")).not.toContainEqual({ id: "g" });
});

it("whc4a_no_icon_for_an_empty_record_or_a_group_row", async () => {
  await mountWith(() => ({ groups: [] }));
  await settled();
  expect(within(rowOf("Release")).queryByRole("button", { name: /changed file/ })).toBeNull();
  cleanup();

  await mountWith(() => RECORD);
  await within(rowOf("Release")).findByRole("button", { name: /changed file/ });
  expect(within(rowOf("g")).queryByRole("button", { name: /changed file/ })).toBeNull();
});

it("whc4a_a_mode_counts_only_its_own_changes", async () => {
  await mountWith(id => id === "ws" ? RECORD : { groups: [] });
  await within(rowOf("Release")).findByRole("button", { name: /changed file/ });
  expect(within(rowOf("m")).queryByRole("button", { name: /changed file/ })).toBeNull();
});

it("whc4a_leader_changes_on_the_row_opens_the_record", async () => {
  const app = createFakeApp();

  app.handlers["rail.tree"] = () => TREE();
  app.handlers["agent.ownedChanges"] = ({ id }) => id === "ws" ? RECORD : { groups: [] };
  app.handlers["agent.compareFile"] = ({ path }) => ({ ...COMPARISON, oldPath: path, newPath: path });
  const connected = await connectProject(app, { name: "p", path: "/p" }, () => false, () => NOW, () => null);

  await connected.rail.settled();
  connected.rail.select("ws");
  void connected.owned.refresh("ws");
  render(() => <ToastHost><ConnectedProjectContext value={connected}><WorktreeControl /><ChangesView /></ConnectedProjectContext></ToastHost>);

  const action = await waitFor(() => {
    const found = captureActions(document.body).find(each => each.value === "action:leader:C");

    if (!found) throw new Error("leader.changes is not available");

    return found;
  });

  action.run();
  await screen.findByRole("region", { name: "Changes: Release" });
});

it("whc4b_a_file_two_agents_changed_is_one_row_with_one_part_per_checkout_and_no_checkout_reads", async () => {
  const { app } = await mountWith(id => id === "ws" ? RECORD : { groups: [] });

  fireEvent.click(await within(rowOf("Release")).findByRole("button", { name: "1 changed file" }));
  const row = await treeRow("shared.ts");

  expect(row.getAttribute("aria-label")).toContain("Ann, Bo");
  fireEvent.click(row);
  await screen.findByText("Ann in /w/a");
  await screen.findByText("Bo in /w/b");
  await waitFor(() => {
    expect(sent(app, "agent.compareFile")).toContainEqual(expect.objectContaining({ record: { repo: "/p", before: "b1", after: "a1" } }));
    expect(sent(app, "agent.compareFile")).toContainEqual(expect.objectContaining({ record: { repo: "/p", before: "b2", after: "a2" } }));
  });
  await settled();

  for (const method of ["agent.repeatScan", "agent.spots", "agent.remoteMain", "agent.fetchRemoteMain"]) expect(sent(app, method)).toEqual([]);
  expect(screen.queryByRole("button", { name: /fetch|remote/i })).toBeNull();
});

it("whc4c_the_record_reads_once_on_first_draw_and_again_only_on_the_named_events", async () => {
  const { app } = await mountWith(id => id === "ws" ? RECORD : { groups: [] });
  const reads = () => sent(app, "agent.ownedChanges").filter(params => JSON.stringify(params) === '{"id":"ws"}').length;

  await within(rowOf("Release")).findByRole("button", { name: "1 changed file" });
  await settled();
  expect(reads()).toBe(1);
  await settled();
  expect(reads()).toBe(1);

  app.emit(event({ name: "agent.status", data: { id: "a", attempt: "1", status_revision: "2", status: { kind: "done", label: "done", since: 0, finished: "1" } } }));
  await waitFor(() => expect(reads()).toBe(2));

  app.emit(event({ name: "agent.toolCall", data: { id: "a", call: { tool: "Read", arguments: "{}", state: "done", started: 0 } } }));
  await settled();
  expect(reads()).toBe(2);

  app.emit(event({ name: "agent.toolCall", data: { id: "ws", call: { tool: "Write", arguments: "{}", state: "done", started: 0 } } }));
  await waitFor(() => expect(reads()).toBe(3));
});

it("whc4b_a_note_belongs_to_one_part_and_editing_it_opens_the_form_in_that_part_only", async () => {
  const { app } = await mountWith(id => id === "ws" ? RECORD : { groups: [] });

  app.handlers["agent.compareFile"] = ({ path, record }) => ({ ...COMPARISON, oldPath: path, newPath: path, old: { ...COMPARISON.old, revision: `${record?.before}` }, new: { ...COMPARISON.new, revision: `${record?.after}` } });
  fireEvent.click(await within(rowOf("Release")).findByRole("button", { name: "1 changed file" }));
  fireEvent.click(await treeRow("shared.ts"));
  await screen.findByText("Bo in /w/b");
  await waitFor(() => expect(vi.mocked(VirtualizedFileDiff).mock.calls.length).toBeGreaterThanOrEqual(2));
  await settled();

  const second = vi.mocked(VirtualizedFileDiff).mock.calls.find(call => call[0]?.onGutterUtilityClick && sent(app, "agent.compareFile").length > 1 && call !== vi.mocked(VirtualizedFileDiff).mock.calls[0]);

  second?.[0]?.onGutterUtilityClick?.({ side: "additions", start: 2, end: 2 });
  fireEvent.input(await screen.findByLabelText(copy.note), { target: { value: "for Bo" } });
  fireEvent.click(within(screen.getByRole("form", { name: copy.lineNote })).getByRole("button", { name: "Save" }));
  await openBatch();
  fireEvent.click(await screen.findByRole("button", { name: copy.editNote(1) }));

  await screen.findByRole("form", { name: copy.lineNote });
  await settled();
  expect(screen.getAllByRole("form", { name: copy.lineNote })).toHaveLength(1);
});

it("whc4d_a_sent_note_belongs_to_its_own_part", () => {
  const partOf = (before: string, after: string, text = COMPARISON.new.text) => ({ ...COMPARISON, old: { ...COMPARISON.old, revision: before }, new: { ...COMPARISON.new, revision: after, text } });
  const one = partOf("b1", "a1");
  const two = partOf("b2", "a2");
  const note = { id: 1, revision: "r", comparison: two, side: "new" as const, start: 1, end: 1, source: "after", text: "for part 2", sent: 1 };
  const changed = partOf("b2", "a3", "edited\nsecond new\n");

  expect(lineAnnotations(one, [note], undefined, [], true)).toEqual([]);
  expect(gatheredNotes(one, [note], true)).toEqual([]);
  expect(outdated(note, one, true)).toBe(false);
  expect(lineAnnotations(two, [note], undefined, [], true)).toHaveLength(1);
  expect(outdated(note, changed, true)).toBe(true);
  expect(outdated(note, partOf("b1", "a3", "edited\nsecond new\n"), true)).toBe(false);
});

it("whc4e_a_removed_part_is_not_read_for_its_notes", async () => {
  let record = RECORD;
  const { app } = await mountWith(id => id === "ws" ? record : { groups: [] });
  let second = "a2";

  app.handlers["agent.compareFile"] = ({ path, record: part }) => ({ ...COMPARISON, oldPath: path, newPath: path, old: { ...COMPARISON.old, revision: `${part?.before}` }, new: { ...COMPARISON.new, revision: part?.after === "a2" ? second : `${part?.after}`, text: part?.after === "a2" && second !== "a2" ? "rewritten\nrest\n" : COMPARISON.new.text } });
  fireEvent.click(await within(rowOf("Release")).findByRole("button", { name: "1 changed file" }));
  fireEvent.click(await treeRow("shared.ts"));
  await screen.findByText("Bo in /w/b");
  await waitFor(() => expect(vi.mocked(VirtualizedFileDiff).mock.calls.length).toBeGreaterThanOrEqual(2));
  await settled();

  const calls = vi.mocked(VirtualizedFileDiff).mock.calls;

  calls[calls.length - 1]?.[0]?.onGutterUtilityClick?.({ side: "additions", start: 1, end: 1 });
  fireEvent.input(await screen.findByLabelText(copy.note), { target: { value: "for Bo" } });
  fireEvent.click(within(screen.getByRole("form", { name: copy.lineNote })).getByRole("button", { name: "Save" }));
  app.handlers["message.send"] = params => message(1, { to: params.to, body: params.body });
  fireEvent.click(await screen.findByRole("button", { name: /Send notes:/ }));
  await openBatch();
  await waitFor(() => expect(document.querySelector(".note-view")?.getAttribute("data-state")).toBe("sent"));

  second = "a9";
  app.emit(event({ name: "agent.toolCall", data: { id: "ws", call: { tool: "Write", arguments: "{}", state: "done", started: 0 } } }));
  await waitFor(() => expect(document.querySelector(".note-view")?.getAttribute("data-state")).toBe("outdated"));

  record = { groups: RECORD.groups.map(group => ({ ...group, files: [file("shared.ts", SHARED.slice(0, 1))] })) };
  app.emit(event({ name: "agent.toolCall", data: { id: "ws", call: { tool: "Write", arguments: "{}", state: "done", started: 1 } } }));
  await waitFor(() => expect(document.querySelectorAll(".module-part")).toHaveLength(0));
  await settled();
  expect(document.querySelector("[data-state=outdated]")).toBeNull();

  second = "a2";
  record = RECORD;
  app.emit(event({ name: "agent.toolCall", data: { id: "ws", call: { tool: "Write", arguments: "{}", state: "done", started: 2 } } }));
  await screen.findByText("Bo in /w/b");
  await waitFor(() => expect(document.querySelector(".note-view")?.getAttribute("data-state")).toBe("sent"));
});
