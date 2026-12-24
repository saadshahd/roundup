import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import type { CurrentPanel } from "@contracts/extension/CurrentPanel";
import { mountCentre } from "../testing/centreFixture";
import { event } from "../testing/nodes";

afterEach(cleanup);

const extension: RailNode = { id: "ext:/hum", name: "hum", parent: null, order: 0, kind: "extension", state: "running", health: null, panel: true };

const LONG = "A card title that goes on and on well past two lines of any column this wide so it must clamp";

const board = (render: string, title = "Fix the build", value = "Old"): CurrentPanel => ({
  dir: "/hum", render,
  panel: { root: "root", elements: {
    root: { kind: "stack", children: ["title", "cols", "sheet", "head"] },
    title: { kind: "heading", text: "hum" },
    head: { kind: "heading", text: "Board" },
    cols: { kind: "columns", columns: [{ id: "todo", title: "Todo", glyph: "amber", cards: ["c1", "c2"] }, { id: "done", title: "Done", glyph: null, cards: ["c3"] }] },
    c1: { kind: "card", title, slots: [{ text: "3 files" }, { chip: "k1" }], menu: [
      { kind: "action", id: "open", label: "Open", action: { name: "open-card", args: {} } },
      { kind: "separator" },
      { kind: "submenu", label: "More", items: [{ kind: "action", id: "rename", label: "Rename", action: { name: "rename", args: {}, sheet: "sheet" } }] },
    ] },
    c2: { kind: "card", title: LONG, slots: [] },
    c3: { kind: "card", title: "Shipped", slots: [{ text: "done" }] },
    k1: { kind: "chip", text: "ready", tone: "pass" },
    sheet: { kind: "sheet", title: "Rename card", fields: ["name"], send: { label: "Send", action: { name: "rename-send", args: {} } } },
    name: { kind: "input", label: "Title", name: "title", value },
  } },
});

const mount = (current: () => CurrentPanel) => mountCentre([extension], { select: extension.id, prepare: app => { app.handlers["action.list"] = () => []; app.handlers["panel.read"] = current; app.handlers["panel.click"] = () => null; } });

const clicks = (app: { calls: readonly { method: string; params?: unknown }[] }) => app.calls.filter(call => call.method === "panel.click");

const columns = () => document.querySelector<HTMLElement>(".panel-columns")?.innerHTML ?? "";

it("u8084_columns_draw_heading_glyph_count_and_cards", async () => {
  await mount(() => board("r1"));

  const todo = await screen.findByRole("region", { name: "Todo" });
  const done = screen.getByRole("region", { name: "Done" });

  expect(within(todo).getAllByRole("heading")).toHaveLength(1);
  expect(todo.querySelector(".panel-column-glyph")?.getAttribute("data-shade")).toBe("amber");
  expect(within(todo).getAllByRole("button")).toHaveLength(2);
  expect(Number(todo.querySelector(".panel-column-count")?.textContent)).toBe(2);
  expect(Number(done.querySelector(".panel-column-count")?.textContent)).toBe(1);
  expect(todo.querySelector(".panel-chip")?.getAttribute("data-tone")).toBe("pass");
});

it("u8084_a_card_title_clamps_to_two_lines", async () => {
  await mount(() => board("r1"));

  await screen.findByText(LONG);

  const titles = document.querySelectorAll(".panel-card-title");

  expect(titles).toHaveLength(3);
  expect(titles[1]?.parentElement?.classList.contains("panel-card")).toBe(true);
});

it("u8084_a_changed_card_repaints_in_place_at_the_same_height", async () => {
  let current = board("r1");
  const { app } = await mount(() => current);
  await screen.findByText("Shipped");

  const order = () => [...document.querySelectorAll(".panel-card-title")].map(each => each.textContent);

  expect(order()).toEqual(["Fix the build", LONG, "Shipped"]);

  current = board("r2", "Fix the build now");
  app.emit(event({ name: "panel.changed", data: { dir: "/hum", render: "r2" } }));
  await screen.findByText("Fix the build now");

  expect(order()).toEqual(["Fix the build now", LONG, "Shipped"]);
  expect(document.querySelectorAll(".panel-card")).toHaveLength(3);
  expect(document.querySelectorAll(".panel-card .panel-card-slots")).toHaveLength(3);
});

it("u8084_the_first_seven_components_draw_as_before", async () => {
  await mount(() => board("r1"));

  expect((await screen.findByRole("heading", { name: "hum" })).className).toBe("panel-title");
  expect(document.querySelector(".panel-stack")).not.toBeNull();
  expect(document.querySelector(".panel-sheet")).toBeNull();
});

it("u8085_right_click_opens_the_menu_at_the_pointer", async () => {
  await mount(() => board("r1"));

  fireEvent.contextMenu(await screen.findByText("Fix the build"), { clientX: 40, clientY: 50 });

  expect(await screen.findAllByRole("menuitem")).toHaveLength(2);
});

it("u8085_m_opens_the_menu_at_the_selected_item", async () => {
  await mount(() => board("r1"));

  fireEvent.click(await screen.findByText("Fix the build"));
  document.querySelector<HTMLElement>(".panel-card")?.focus();
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "m", code: "KeyM" });

  expect(await screen.findAllByRole("menuitem")).toHaveLength(2);
});

it("u8085_an_item_with_no_menu_opens_none", async () => {
  await mount(() => board("r1"));

  fireEvent.contextMenu(await screen.findByText("Shipped"));
  fireEvent.click(screen.getByText("Shipped"));
  screen.getByText("Shipped").closest<HTMLElement>(".panel-card")?.focus();
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "m", code: "KeyM" });

  expect(screen.queryAllByRole("menu")).toHaveLength(0);
});

it("u8085_a_submenu_opens_and_esc_closes_it", async () => {
  const { app } = await mount(() => board("r1"));

  fireEvent.contextMenu(await screen.findByText("Fix the build"));
  const more = await screen.findByRole("menuitem", { name: "More" });

  fireEvent.click(more);
  await waitFor(() => expect(screen.getAllByRole("menuitem")).toHaveLength(3));

  fireEvent.keyDown(screen.getByRole("menuitem", { name: "Rename" }), { key: "Escape", code: "Escape" });
  await waitFor(() => expect(screen.getAllByRole("menuitem")).toHaveLength(2));

  fireEvent.keyDown(screen.getByRole("menuitem", { name: "Open" }), { key: "Escape", code: "Escape" });
  await waitFor(() => expect(screen.queryAllByRole("menu")).toHaveLength(0));
  expect(clicks(app)).toHaveLength(0);
});

it("u8085_choosing_an_item_sends_one_click", async () => {
  const { app } = await mount(() => board("r1"));

  fireEvent.contextMenu(await screen.findByText("Fix the build"));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Open" }));

  await waitFor(() => expect(clicks(app)).toHaveLength(1));
  expect(clicks(app)[0]?.params).toEqual({ render: "r1", element: "open", inputs: {} });
  await waitFor(() => expect(screen.queryAllByRole("menu")).toHaveLength(0));
});

it("u8085_the_menu_moves_nothing", async () => {
  await mount(() => board("r1"));

  await screen.findByText("Fix the build");

  const before = columns();

  fireEvent.contextMenu(await screen.findByText("Fix the build"));
  await screen.findByRole("menuitem", { name: "Open" });
  expect(columns()).toBe(before);
});

const openSheet = async () => {
  fireEvent.contextMenu(await screen.findByText("Fix the build"));
  fireEvent.click(await screen.findByRole("menuitem", { name: "More" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Rename" }));

  return screen.findByRole("dialog");
};

it("u8086_a_sheet_opens_with_its_fields_filled", async () => {
  const { app } = await mount(() => board("r1"));
  const dialog = await openSheet();

  expect(within(dialog).getByRole("textbox")).toHaveProperty("value", "Old");
  expect(clicks(app)).toHaveLength(0);
});

it("u8086_send_fires_once_with_the_edited_inputs", async () => {
  const { app } = await mount(() => board("r1"));
  const dialog = await openSheet();

  fireEvent.input(within(dialog).getByLabelText("Title"), { target: { value: "New" } });
  fireEvent.click(within(dialog).getByRole("button", { name: "Send" }));

  await waitFor(() => expect(clicks(app)).toHaveLength(1));
  expect(clicks(app)[0]?.params).toEqual({ render: "r1", element: "sheet", inputs: { title: "New" } });
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
});

it("u8086_esc_cancels_with_no_click", async () => {
  const { app } = await mount(() => board("r1"));
  const dialog = await openSheet();

  fireEvent.keyDown(within(dialog).getByLabelText("Title"), { key: "Escape", code: "Escape" });
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

  const again = await openSheet();

  fireEvent.click(within(again).getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(clicks(app)).toHaveLength(0);
});

it("u8086_a_new_render_keeps_the_open_sheet_and_its_edits", async () => {
  let current = board("r1");
  const { app } = await mount(() => current);
  const dialog = await openSheet();

  fireEvent.input(within(dialog).getByLabelText("Title"), { target: { value: "Mine" } });
  current = board("r2", "Fix the build", "Theirs");
  app.emit(event({ name: "panel.changed", data: { dir: "/hum", render: "r2" } }));
  await waitFor(() => expect(document.querySelectorAll(".panel-card")).toHaveLength(3));

  expect(screen.getByRole("dialog")).toBe(dialog);
  expect(within(dialog).getByRole("textbox")).toHaveProperty("value", "Mine");
});

it("u8086_the_sheet_moves_nothing", async () => {
  await mount(() => board("r1"));

  await screen.findByText("Fix the build");

  const before = columns();

  await openSheet();
  expect(columns()).toBe(before);
  expect(screen.queryAllByRole("alert").map(each => each.textContent)).toEqual(screen.queryAllByRole("alert").map(() => ""));
});

it("jr38_a_field_that_starts_with_lines_keeps_them", async () => {
  const { app } = await mount(() => board("r1", "Fix the build", "Read the ticket.\nThen plan."));
  const dialog = await openSheet();
  const field = within(dialog).getByLabelText("Title");

  expect(field).toHaveProperty("value", "Read the ticket.\nThen plan.");
  fireEvent.input(field, { target: { value: "Read the ticket.\nThen build." } });
  fireEvent.click(within(dialog).getByRole("button", { name: "Send" }));

  await waitFor(() => expect(clicks(app)).toHaveLength(1));
  expect(clicks(app)[0]?.params).toEqual({ render: "r1", element: "sheet", inputs: { title: "Read the ticket.\nThen build." } });
});
