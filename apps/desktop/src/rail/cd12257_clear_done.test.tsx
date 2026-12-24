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

const open = async (app: Parameters<typeof railCallsTo>[0]) => {
  const trigger = icon();

  if (!trigger) throw new Error("no Clear done icon");

  const before = railCallsTo(app, "workstream.clear_finished").length;
  fireEvent.click(trigger);
  await waitFor(() => expect(railCallsTo(app, "workstream.clear_finished")).toHaveLength(before + 1));
  await screen.findByRole("dialog");
};

it("cd12257a_clear_done_shows_only_for_a_finished_and_seen_agent", async () => {
  const { app } = await mount();
  fireEvent.mouseOver(rowOf("w"));
  expect(icons().length).toBeGreaterThan(0);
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
  expect(within(dialog).getAllByRole("listitem").map(li => li.textContent)).toEqual(["a", "b", "c", "1 asking you", "1 has an open Todo"]);
  expect(document.activeElement).toBe(within(dialog).getAllByRole("button").at(-1));
  expect(railCallsTo(app, "workstream.clear_finished")).toHaveLength(1);
});

it("cd12257c_enter_clears_once_and_focuses_the_row", async () => {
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

it("cd12257c_escape_and_keep_send_no_clear", async () => {
  const { app } = await mount();
  await open(app);
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape", code: "Escape" });
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  await waitFor(() => expect(document.activeElement).toBe(icon()));
  await open(app);
  fireEvent.click(screen.getByRole("button", { name: "Keep" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  await waitFor(() => expect(document.activeElement).toBe(icon()));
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
  expect(screen.getByText(toastCopy.clearedKept(2, copy.clearStayLine(1, "asking you")))).toBeTruthy();
  expect(rowOf("c")).toBeTruthy();
  cleanup();

  const failing = await mount(tree(), params => { if (params.preview) return previewed; throw new Error("Daemon offline"); });
  await open(failing.app);
  fireEvent.click(screen.getByRole("button", { name: "Clear 3" }));
  await waitFor(() => expect(document.activeElement).toBe(icon()));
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
