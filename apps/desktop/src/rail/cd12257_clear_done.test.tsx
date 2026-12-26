import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it } from "vitest";
import type { ClearFinished } from "@contracts/workstream/ClearFinished";
import { agent, NOW, workstream } from "../testing/nodes";
import { copy as toastCopy } from "../toasts/copy";
import { copy } from "./copy";
import { stayLines } from "./clearDone";
import { mountRail, railCallsTo, rowOf, settled } from "./railFixture";

afterEach(cleanup);

const finished = (id: string, parent = "w") => agent(id, "idle", "ready", { parent, status: { kind: "idle", label: "ready", since: NOW, finished: "1" } });

const working = (id: string) => agent(id, "working", "working", { parent: "w" });

const item = (id: string, reason?: ClearFinished["refused"][number]["reason"]): ClearFinished["cleared"][number] => reason ? { kind: "agent", id, name: id, reason } : { kind: "agent", id, name: id };

const previewed: ClearFinished = { cleared: [item("a"), item("b"), item("c")], refused: [item("asker", "asking"), item("owner", "open_todo")], summary: "", operation: "op-1" };

const pending = new Promise<ClearFinished>(() => {});

const tree = () => [workstream("w"), finished("a"), finished("b"), finished("c"), finished("asker"), finished("owner"), working("busy")];

const mount = async (nodes = tree(), handler: (params: { preview?: boolean }) => ClearFinished | Promise<ClearFinished> = params => params.preview ? previewed : { ...previewed, refused: [] }) => {
  const mounted = await mountRail(nodes, [], undefined, undefined, { undoToasts: true }, [], undefined, app => {
    app.handlers["workstream.clear_finished"] = handler;
    app.handlers["rail.restore"] = () => ({ removed: [], kept: [], deletion: null });
  });

  await settled();

  return mounted;
};

const icon = () => within(rowOf("w")).queryByRole("button", { name: "Clear done" });

const icons = () => within(rowOf("w")).queryAllByRole("button", { name: "Clear done" });

const pickClear = async (app: Parameters<typeof railCallsTo>[0]) => {
  fireEvent.contextMenu(rowOf("w"));
  await app.pickMenu("Clear done");
};

const open = async (app: Parameters<typeof railCallsTo>[0]) => {
  const before = railCallsTo(app, "workstream.clear_finished").length;
  await pickClear(app);
  await waitFor(() => expect(railCallsTo(app, "workstream.clear_finished")).toHaveLength(before + 1));
  await screen.findByRole("dialog");
};

it("cd12257a_clear_done_shows_only_for_a_finished_and_seen_agent", async () => {
  const { app } = await mount();
  expect(icon()?.closest(".action-slot")?.getAttribute("data-slot")).toBe("restart");
  fireEvent.contextMenu(rowOf("w"));
  expect(app.menuLabels()).toContain("Clear done");
  await app.closeMenu();
  expect(railCallsTo(app, "workstream.clear_finished")).toEqual([]);
  cleanup();

  const idle = await mount([workstream("w"), working("a"), working("b")]);
  expect(icons().length).toBeLessThan(1);
  fireEvent.contextMenu(rowOf("w"));
  expect(idle.app.menuLabels()).not.toContain("Clear done");
  expect(railCallsTo(idle.app, "workstream.clear_finished")).toEqual([]);
});

it("cd12257b_the_card_names_who_goes_and_who_stays", async () => {
  const { app } = await mount();
  await open(app);
  expect(railCallsTo(app, "workstream.clear_finished")).toEqual([{ id: "w", agents: ["a", "b", "c", "asker", "owner"], todos: [], preview: true }]);
  const dialog = screen.getByRole("dialog");
  expect(within(dialog).getByRole("heading", { name: copy.clearTitle(3) })).toBeTruthy();
  expect(within(dialog).getAllByRole("listitem").map(li => li.textContent)).toEqual(["a", "b", "c", `asker${copy.clearNotes.asking}`, `owner${copy.clearNotes.open_todo}`]);
  expect(document.activeElement).toBe(within(dialog).getAllByRole("button").at(-1));
  expect(railCallsTo(app, "workstream.clear_finished")).toHaveLength(1);
});

it("crr7_cd12257c_enter_clears_once_and_focuses_the_row", async () => {
  const { app, rail } = await mount();
  rail.select("a");
  await open(app);
  const dialog = screen.getByRole("dialog");
  const buttons = within(dialog).getAllByRole("button");
  expect(document.activeElement).toBe(buttons.at(-1));
  await userEvent.tab({ shift: true });
  expect(document.activeElement).toBe(buttons.at(-2));
  await userEvent.tab();
  expect(document.activeElement).toBe(buttons.at(-1));
  await userEvent.keyboard("{Enter}");
  await waitFor(() => expect(railCallsTo(app, "workstream.clear_finished")).toHaveLength(2));
  expect(railCallsTo(app, "workstream.clear_finished")[1]).toEqual({ id: "w", agents: ["a", "b", "c"], todos: [] });
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(rail.selected()).toBe("w");
  expect(document.activeElement).toBe(rowOf("w"));
});

it("cd12257c_the_icon_opens_the_menus_card_and_gives_focus_to_the_row", async () => {
  const { app, rail } = await mount([workstream("w", { feedback_drafts: 1 }), ...tree().slice(1)]);
  rail.select("busy");

  const press = async () => {
    const trigger = icon();

    if (!trigger) throw new Error("no Clear done icon");
    trigger.focus();
    expect(document.activeElement).toBe(trigger);
    await userEvent.keyboard("{Enter}");
    expect(within(await screen.findByRole("dialog")).getByRole("heading", { name: copy.clearTitle(3) })).toBeTruthy();
  };

  await press();
  expect(railCallsTo(app, "workstream.clear_finished")).toEqual([{ id: "w", agents: ["a", "b", "c", "asker", "owner"], todos: [], preview: true }]);
  await userEvent.keyboard("{Escape}");
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  await waitFor(() => expect(document.activeElement).toBe(rowOf("w")));
  await press();
  fireEvent.click(screen.getByRole("button", { name: copy.keep }));
  await waitFor(() => expect(document.activeElement).toBe(rowOf("w")));
  expect(rail.selected()).toBe("busy");
});

it("cd12257c_escape_and_keep_send_no_clear", async () => {
  const { app } = await mount();
  await open(app);
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape", code: "Escape" });
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  await waitFor(() => expect(document.activeElement).toBe(rowOf("w")));
  await open(app);
  fireEvent.click(screen.getByRole("button", { name: "Keep" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  await waitFor(() => expect(document.activeElement).toBe(rowOf("w")));
  expect(railCallsTo(app, "workstream.clear_finished")).toEqual(Array(2).fill({ id: "w", agents: ["a", "b", "c", "asker", "owner"], todos: [], preview: true }));
});

it("cd12257d_undo_restores_all_cleared_agents_with_one_call", async () => {
  const { app, rail } = await mount();
  await open(app);
  fireEvent.click(screen.getByRole("button", { name: "Clear 3" }));
  fireEvent.click(await screen.findByRole("button", { name: /^Undo/ }));
  await waitFor(() => expect(railCallsTo(app, "rail.restore")).toEqual([{ project: "project-0000000000000000", operation: "op-1" }]));
  expect(rail.nodes.map(node => node.id)).toEqual(expect.arrayContaining(["a", "b", "c"]));
});

it("cd12257e_the_toast_names_kept_and_failed_clears", async () => {
  const kept = await mount(tree(), params => params.preview ? previewed : { ...previewed, cleared: previewed.cleared.slice(0, 2), refused: [item("c", "asking")] });
  await open(kept.app);
  fireEvent.click(screen.getByRole("button", { name: "Clear 3" }));
  await screen.findByRole("button", { name: /^Undo/ });
  expect(screen.getByText(toastCopy.clearedKept(toastCopy.clearedMany(2), copy.clearStayLine(1, "asking you")))).toBeTruthy();
  expect(rowOf("c")).toBeTruthy();
  cleanup();

  const failing = await mount(tree(), params => { if (params.preview) return previewed; throw new Error("Daemon offline"); });
  await open(failing.app);
  fireEvent.click(screen.getByRole("button", { name: "Clear 3" }));
  await waitFor(() => expect(document.activeElement).toBe(rowOf("w")));
  expect(screen.queryByRole("button", { name: /^Undo/ })).toBeNull();
  expect(await screen.findByText(copy.clearFailed("Daemon offline"))).toBeTruthy();

  for (const name of ["a", "b", "c", "asker", "owner"]) expect(rowOf(name)).toBeTruthy();
});

it("cd12257c_forty_agents_leave_in_the_next_frame", async () => {
  const many = Array.from({ length: 40 }, (_, index) => `f${index}`);
  const big: ClearFinished = { cleared: many.map(id => item(id)), refused: [], summary: "", operation: "op-40" };
  const { app } = await mount([workstream("w"), ...many.map(id => finished(id))], params => params.preview ? big : pending);
  await open(app);
  fireEvent.click(screen.getByRole("button", { name: "Clear 40" }));
  await new Promise(resolve => requestAnimationFrame(() => resolve(null)));

  for (const id of many) expect(document.querySelector(`[role="treeitem"][data-id="${id}"]`)).toBeNull();
});

it("cd12257b_unmapped_reasons_still_get_a_stay_line", () => {
  expect(stayLines([item("x", "not_in_workstream"), { kind: "agent", id: "y", name: "y" }, item("z", "not_finished")])).toEqual(["2 are kept"]);
});

const unmerged: ClearFinished = { cleared: [item("a", "unlanded"), item("b", "dirty_worktree"), item("c", "unreported")], refused: [], summary: "", operation: "op-2" };

it("cdc1_unmerged_and_unreported_work_goes_with_its_reason", async () => {
  const { app } = await mount([workstream("w"), finished("a"), finished("b"), finished("c")], () => unmerged);
  await open(app);
  const dialog = screen.getByRole("dialog");
  expect(within(dialog).getAllByRole("listitem").map(li => li.textContent)).toEqual([`a${copy.clearNotes.unlanded}`, `b${copy.clearNotes.dirty_worktree}`, `c${copy.clearNotes.unreported}`]);
  expect(within(dialog).getByText(copy.clearUndo)).toBeTruthy();
  fireEvent.click(within(dialog).getByRole("button", { name: "Clear 3" }));
  await waitFor(() => expect(railCallsTo(app, "workstream.clear_finished")).toHaveLength(2));
});

it("cdc5_a_slow_read_shows_the_ring_and_one_press_reads_once", async () => {
  const slow = await mount(tree(), () => pending);
  await pickClear(slow.app);
  await waitFor(() => expect(icon()?.getAttribute("aria-busy")).toBe("true"));
  await pickClear(slow.app);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(railCallsTo(slow.app, "workstream.clear_finished")).toHaveLength(1);
  cleanup();

  const fast = await mount();
  await open(fast.app);
  expect(icon()?.hasAttribute("aria-busy")).toBe(false);
});

it("cdc6_a_failed_read_shows_its_cause_and_retries_in_place", async () => {
  const failure = new Error("Daemon offline");
  let reads = 0;

  const { app } = await mount(tree(), () => {
    if (++reads === 1) throw failure;

    return previewed;
  });

  await open(app);
  const dialog = screen.getByRole("dialog");

  expect(within(dialog).getByRole("heading", { name: copy.clearUnread })).toBeTruthy();

  const cause = within(dialog).getByRole("status").textContent;

  expect(cause === failure.message).toBe(true);
  expect(within(dialog).getByRole("button", { name: copy.close })).toBeTruthy();
  fireEvent.click(within(dialog).getByRole("button", { name: copy.retry }));
  await waitFor(() => expect(within(screen.getByRole("dialog")).getByRole("heading", { name: copy.clearTitle(3) })).toBeTruthy());
  expect(railCallsTo(app, "workstream.clear_finished")).toHaveLength(2);
});

it("cdc7_nothing_to_clear_shows_no_icon_and_no_disabled_button", async () => {
  const waiting = (id: string, kind: "wake" | "ask") => ({ ...finished(id), waits: [{ id: "1", kind, name: "x", endable: false }] });
  const hidden = await mount([workstream("w"), waiting("a", "wake"), waiting("b", "ask")]);
  expect(icons().length).toBeLessThan(1);
  fireEvent.contextMenu(rowOf("w"));
  expect(hidden.app.menuLabels()).not.toContain("Clear done");
  cleanup();

  const { app } = await mount([workstream("w"), finished("asker")], () => ({ cleared: [], refused: [item("asker", "asking")], summary: "", operation: "op-3" }));
  await open(app);
  const dialog = screen.getByRole("dialog");
  expect(within(dialog).getByRole("heading", { name: copy.clearNone })).toBeTruthy();
  expect(within(dialog).getAllByRole("button").map(button => button.textContent)).toEqual(["asker", copy.close]);
});

it("cdc8_a_name_opens_its_agent_and_clears_nothing", async () => {
  const { app, rail } = await mount();
  await open(app);
  fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "asker" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(rail.selected()).toBe("asker");
  expect(railCallsTo(app, "workstream.clear_finished")).toHaveLength(1);
});
