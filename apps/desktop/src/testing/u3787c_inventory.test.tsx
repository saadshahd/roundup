import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import { renderTabs, path } from "../header/stripFixture";
import { agent, door, workstream, USER } from "./nodes";
import { padHandlers, todoHandlers } from "./stores";
import { padOf } from "../pads/padsFixture";
import { todo } from "../todos/testHarness";
import { openProjectPage } from "./menuProbe";
import { showPadsSearch, showShelfTab } from "./shelfTabs";
import { settled } from "../rail/railFixture";

// Final App inventory: Todo creator controls and shared Pad Home groups use the Shelf holder.
const shelf = ["Todos", "Pads"] as const;

const names = ["Alpha", "Bravo", "Charlie", "Delta", "Éclair"];

const owner = { kind: "agent", id: "a", parent: null } as const;

afterEach(() => { cleanup(); localStorage.clear(); });

const openShelf = async (tab: typeof shelf[number]) => {
  const { app } = renderTabs({ p: [agent("a", "idle", "ready", { name: "owner" })] });
  const daemon = app.of(path("p"));
  Object.assign(daemon.handlers, tab === "Todos"
    ? todoHandlers({ todos: names.map((title, i) => todo(i + 1, { title, creator: owner })) }, () => {})
    : padHandlers({ pads: names.map(name => padOf(name, USER)), history: [] }, () => {}));
  await screen.findByLabelText("Rail", { selector: '[role="tree"]' });
  openProjectPage("view:workstreams", path("p"));

  if (tab === "Todos") {
    const control = await waitFor(() => {
      const found = document.querySelector<HTMLElement>('[data-id="a"] [data-pads-control]');
      expect(found).not.toBeNull();

      return found!;
    });

    fireEvent.click(control);
  } else {
    showShelfTab("Pads");
  }

  const rows = await waitFor(() => {
    if (tab === "Pads") showPadsSearch();
    const found = [...document.querySelectorAll<HTMLElement>(tab === "Todos" ? ".shelf .todo-row-button" : ".shelf .pad-name")];
    expect(found).toHaveLength(5);

    return found;
  });

  await settled();

  return { app: daemon, rows };
};

it.each(shelf)("u3787c_each_list_navigates_visible_rows Shelf navigation %s", async tab => {
  const { app, rows } = await openShelf(tab);
  const before = app.calls.length;
  rows[0]!.focus();

  for (const [key, at] of [["ArrowUp", 0], ["ArrowDown", 1], ["ArrowUp", 0], ["End", 4], ["ArrowDown", 4], ["Home", 0]] as const) {
    fireEvent.keyDown(document.activeElement!, { key });
    await settled();
    expect(document.activeElement).toBe(rows[at]);
  }

  expect(document.querySelector('.drawer[data-open="true"]')).toBeNull();
  expect(app.calls.slice(before)).toEqual([]);
});

it.each(shelf)("u3787c_each_list_selects_only_visible_rows Shelf navigation %s", async tab => {
  const { app, rows } = await openShelf(tab);
  const before = app.calls.length;
  const selected = () => rows.filter(row => row.getAttribute("aria-pressed") === "true");

  for (const [at, metaKey, shiftKey, expected] of [[2, false, true, [2]], [0, true, false, [0, 2]], [0, true, false, [2]], [3, true, true, [0, 1, 2, 3]], [1, false, true, [0, 1]]] as const) {
    fireEvent.click(rows[at]!, { metaKey, shiftKey });
    await settled();
    expect(selected()).toEqual(expected.map(index => rows[index]));
  }

  rows[0]!.focus();
  fireEvent.keyDown(rows[0]!, { key: "a", metaKey: true });
  await settled();
  expect(selected()).toEqual(rows);
  expect(document.querySelector('.drawer[data-open="true"]')).toBeNull();
  expect(app.calls.slice(before)).toEqual([]);
});

const renames = ["Todo", "Pad", "Workstream", "Agent"] as const;

it.each(renames.flatMap(kind => (kind === "Todo" || kind === "Pad" ? ["F2", "native Rename"] : ["native Rename"]).map(opening => ({ kind, opening }))))("u3787c_escape_restores_the_name App $kind $opening", async ({ kind, opening }) => {
  const node = kind === "Workstream" ? door("a", "idle", "ready", { name: "Original" }) : agent("a", "idle", "ready", { name: "Original" });
  const { app } = renderTabs({ p: [node] });
  const daemon = app.of(path("p"));
  Object.assign(daemon.handlers, todoHandlers({ todos: [todo(1, { title: "Original" })] }, () => {}), padHandlers({ pads: [padOf("Original", USER)], history: [] }, () => {}));
  await screen.findByLabelText("Rail", { selector: '[role="tree"]' });
  openProjectPage("view:workstreams", path("p"));
  await waitFor(() => expect(document.querySelector('.rail-row[data-id="a"]')).not.toBeNull());

  if (kind === "Todo" || kind === "Pad") {
    showShelfTab(kind === "Todo" ? "Todos" : "Pads");

    if (kind === "Todo") {
      const group = await waitFor(() => {
        const found = document.querySelector<HTMLElement>('.todos-tab [data-shelf-group="unassigned"] .shelf-group-control');
        expect(found).not.toBeNull();

        return found!;
      });

      if (group.getAttribute("aria-expanded") !== "true") fireEvent.click(group);
      await waitFor(() => expect(group.getAttribute("aria-expanded")).toBe("true"));
    }

    await settled();
  }

  const selector = kind === "Todo" ? '.shelf [data-todo="1"] .todo-row-button' : kind === "Pad" ? '.shelf [data-pad="Original"] .pad-name' : '.rail-row[data-id="a"]';

  const row = await waitFor(() => {
    if (kind === "Pad") showPadsSearch();
    const found = document.querySelector<HTMLElement>(selector);
    expect(found).not.toBeNull();

    return found!;
  });

  const savedName = row.textContent;

  row.focus();
  await settled();

  if (opening === "native Rename") { fireEvent.contextMenu(row); await app.pickMenu("Rename"); }
  else fireEvent.keyDown(row, { key: "F2" });
  const field = await screen.findByRole<HTMLInputElement>("textbox", { name: "Name" });
  const text = "  e\u0301 🧭 日本語  ";
  // The opened field's own effects land before a keystroke, as a browser's microtask lands them.
  flush();
  fireEvent.input(field, { target: { value: text } });
  flush();
  const underlying = vi.fn();
  document.addEventListener("keydown", underlying);

  try { fireEvent.keyDown(field, { key: "Escape" }); }
  finally { document.removeEventListener("keydown", underlying); }

  await waitFor(() => expect(document.activeElement).toBe(document.querySelector(selector)));
  expect(document.querySelector(selector)?.textContent).toBe(savedName);
  expect(underlying).not.toHaveBeenCalled();
  expect(daemon.calls.filter(call => ["rail.rename", "todo.update", "pad.rename", "terminal.write"].includes(call.method))).toEqual([]);
  fireEvent.keyDown(document.activeElement!, { key: "F2" });
  expect((await screen.findByRole<HTMLInputElement>("textbox", { name: "Name" })).value).toBe(text);
});

it.each([workstream, (id: string) => agent(id, "idle", "ready")])("u3787c_each_list_navigates_visible_rows App Rail %#", async make => {
  renderTabs({ p: names.map((name, order) => ({ ...make(`row-${order}`), name, order })) });
  await screen.findByLabelText("Rail", { selector: '[role="tree"]' });
  openProjectPage("view:workstreams", path("p"));

  const rows = await waitFor(() => {
    const found = [...document.querySelectorAll<HTMLElement>(".rail-row")];
    expect(found).toHaveLength(5);

    return found;
  });

  const heading = screen.getByLabelText("Rail", { selector: '[role="tree"]' }).querySelector(".section-head");
  const shown = make === workstream ? rows.flatMap(row => [row, document.querySelector<HTMLElement>(`[role=treeitem][data-id="board:${row.dataset.id}"]`)!]) : rows;
  const bottom = shown[shown.length - 1]!;
  rows[2]!.focus();

  for (const [key, target] of [["Home", heading], ["ArrowUp", heading], ["ArrowDown", shown[0]], ["ArrowDown", shown[1]], ["ArrowUp", shown[0]], ["End", bottom], ["ArrowDown", bottom], ["B", bottom]] as const) {
    fireEvent.keyDown(document.activeElement!, { key });
    await settled();
    expect(document.activeElement).toBe(target);
  }
});

it.each([workstream, (id: string) => agent(id, "idle", "ready")])("u3787c_each_list_selects_only_visible_rows App Rail %#", async make => {
  const { app } = renderTabs({ p: names.map((name, order) => ({ ...make(`row-${order}`), name, order })) });
  await screen.findByLabelText("Rail", { selector: '[role="tree"]' });
  openProjectPage("view:workstreams", path("p"));

  const rows = await waitFor(() => {
    const found = [...document.querySelectorAll<HTMLElement>(".rail-row")];
    expect(found).toHaveLength(5);

    return found;
  });

  await settled();
  const daemon = app.of(path("p"));
  const before = daemon.calls.length;
  const selected = () => rows.filter(row => row.hasAttribute("data-selected"));

  // U3787c's Rail clause: a range starts at the tree's anchor (the last row chosen or ⌘-toggled) and keeps the ⌘-clicked rows, and ⌘⇧-click ranges as ⇧-click does.
  for (const [at, metaKey, shiftKey, expected] of [[1, true, false, [1]], [3, false, true, [1, 2, 3]], [2, true, false, [1, 3]], [4, true, true, [1, 2, 3, 4]], [0, false, true, [0, 1, 2, 3]]] as const) {
    fireEvent.click(rows[at]!, { metaKey, shiftKey });
    await settled();
    expect(selected()).toEqual(expected.map(index => rows[index]));
  }

  rows[0]!.focus();
  fireEvent.keyDown(rows[0]!, { key: "a", metaKey: true });
  await settled();
  expect(selected()).toEqual(rows);
  expect(document.querySelector('.drawer[data-open="true"]')).toBeNull();
  expect(daemon.calls.slice(before)).toEqual([]);
});
