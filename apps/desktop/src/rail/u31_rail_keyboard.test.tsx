import { cleanup, fireEvent, screen } from "@solidjs/testing-library";
import { afterEach, describe, expect, it } from "vitest";
import { flush } from "solid-js";
import { agent, event, workstream, terminal } from "../testing/nodes";
import type { EmulatorFactory } from "../terminal/emulator";
import { mountRail, rowOf, settled, tabbableRows } from "./railFixture";

afterEach(cleanup);

const press = (key: string) => fireEvent.keyDown(document.activeElement ?? document, { key });

/** A terminal screen that is actually focusable, standing in for xterm's real helper textarea. */
const focusableEmulator = (): EmulatorFactory => () => {
  const field = document.createElement("textarea");

  return {
    write: () => {},
    setSize: () => {},
    setFontSize: () => {},
    reset: () => {},
    selection: () => "",
    turns: () => [],
    selectTurn: () => {},
    onLink: () => {},
    paste: () => {},
    onInput: () => {},
    show: (host) => {
      host.replaceChildren(field);
      field.focus();

      return { cols: 80, rows: 24 };
    },
    fit: () => ({ cols: 80, rows: 24 }),
    focus: () => field.focus(),
    isAtBottom: () => true,
    onScroll: () => {},
    scrollToBottom: () => {},
    dispose: () => {},
  };
};

describe("u31 rail keyboard", () => {
  it("u31_arrow_down_in_the_rename_field_does_not_cancel_the_rename", async () => {
    await mountRail([agent("a", "idle", "x"), agent("b", "idle", "x")]);
    fireEvent.dblClick(screen.getByText("a"));
    const field = screen.getByLabelText("Name");
    field.focus();

    fireEvent.keyDown(field, { key: "ArrowDown" });

    expect(document.activeElement).toBe(field);
  });

  it("u31_enter_on_the_collapse_button_does_not_select_the_row", async () => {
    const { rail } = await mountRail([workstream("g")]);
    const button = screen.getByRole("button", { name: "Collapse" });
    button.focus();

    fireEvent.keyDown(button, { key: "Enter" });

    expect(rail.selected()).toBeNull();
  });

  it("u31_down_moves_focus_to_the_next_row", async () => {
    await mountRail([agent("a", "idle", "x"), agent("b", "idle", "x")]);
    rowOf("a").focus();

    press("ArrowDown");

    await settled();

    expect(document.activeElement).toBe(rowOf("b"));
  });

  it("u31_up_moves_focus_to_the_previous_row", async () => {
    const { rail } = await mountRail([agent("a", "idle", "x"), agent("b", "idle", "x"), agent("c", "idle", "x")]);
    rail.select("b");
    rowOf("c").focus();

    press("ArrowUp");

    await settled();

    expect(document.activeElement).toBe(rowOf("b"));
  });

  it("u31_down_does_not_wrap_past_the_last_row", async () => {
    const { rail } = await mountRail([agent("a", "idle", "x"), agent("b", "idle", "x"), agent("c", "idle", "x")]);
    rail.select("a");
    rowOf("c").focus();

    press("ArrowDown");

    await settled();

    expect(document.activeElement).toBe(rowOf("c"));
  });

  it("u31_down_after_that_enter_moves_from_the_row_that_has_focus", async () => {
    const { rail } = await mountRail([agent("a", "idle", "x"), agent("b", "idle", "x"), agent("c", "idle", "x")]);
    rail.select("a");
    rowOf("b").focus();
    press("Enter");
    await settled();

    press("ArrowDown");

    await settled();

    expect(document.activeElement).toBe(rowOf("c"));
    expect(rail.selected()).toBe("b");
  });

  it("u31_arrow_down_moves_from_a_row_focused_directly_even_when_another_row_is_tabbable", async () => {
    await mountRail([agent("a", "idle", "x"), agent("b", "idle", "x"), agent("c", "idle", "x")]);
    rowOf("b").focus();

    press("ArrowDown");

    await settled();

    expect(document.activeElement).toBe(rowOf("c"));
  });

  it("u31_up_does_not_wrap_past_the_first_heading", async () => {
    await mountRail([agent("a", "idle", "x"), agent("b", "idle", "x")]);
    const head = document.querySelector<HTMLButtonElement>(".rail-tree .section-head")!;
    head.focus();

    press("ArrowUp");

    await settled();

    expect(document.activeElement).toBe(head);
  });

  it("u31_a_collapsed_groups_children_are_skipped", async () => {
    await mountRail([workstream("g"), agent("hidden", "idle", "x", { parent: "g" }), agent("after", "idle", "x")]);
    fireEvent.click(screen.getByRole("button", { name: "Collapse" }));
    await settled();
    rowOf("g").focus();

    press("ArrowDown");

    await settled();

    expect(document.activeElement).toBe(document.querySelectorAll('.rail-tree .section-head')[1]);
    press("ArrowDown");
    await settled();
    expect(document.activeElement).toBe(rowOf("after"));
  });

  it("u31_enter_calls_no_method_of_its_own", async () => {
    const { app, rail } = await mountRail([agent("a", "idle", "x"), agent("b", "idle", "x")]);
    rowOf("a").focus();
    press("ArrowDown");
    await settled();
    const before = app.calls.length;

    press("Enter");

    await settled();

    expect(rail.selected()).toBe("b");
    expect(app.calls.length).toBe(before);
  });

  it("u31_with_nothing_selected_the_first_row_is_tabbable", async () => {
    await mountRail([agent("a", "idle", "x"), agent("b", "idle", "x")]);

    const tabbable = tabbableRows();

    expect(tabbable).toEqual([rowOf("a")]);
  });

  it("u31_moving_focus_with_the_arrow_keys_does_not_move_the_roving_tabindex", async () => {
    await mountRail([agent("a", "idle", "x"), agent("b", "idle", "x")]);
    rowOf("a").focus();

    press("ArrowDown");

    await settled();

    expect(document.activeElement).toBe(rowOf("b"));
    expect(rowOf("a").tabIndex).toBe(0);
    expect(rowOf("b").tabIndex).toBe(-1);
  });

  it("u31_selecting_a_row_moves_the_roving_tabindex_to_it", async () => {
    const { rail } = await mountRail([agent("a", "idle", "x"), agent("b", "idle", "x")]);
    expect(tabbableRows()).toEqual([rowOf("a")]);

    rail.select("b");
    flush();

    expect(tabbableRows()).toEqual([rowOf("b")]);
  });

  it("u31_deselecting_returns_the_roving_tabindex_to_the_first_row", async () => {
    const { rail } = await mountRail([agent("a", "idle", "x"), agent("b", "idle", "x")]);
    rail.select("b");

    rail.select(null);

    expect(tabbableRows()).toEqual([rowOf("a")]);
  });

  it("u31_collapsing_the_selected_rows_group_moves_the_roving_tabindex_to_the_first_row", async () => {
    const { rail } = await mountRail([
      workstream("g"),
      agent("child", "idle", "x", { parent: "g" }),
      agent("after", "idle", "x"),
    ]);

    rail.select("child");

    fireEvent.click(screen.getByRole("button", { name: "Collapse" }));

    await settled();

    expect(screen.getAllByRole("treeitem").filter((row) => row.hasAttribute("data-id"))).toHaveLength(2);
    expect(tabbableRows()).toEqual([rowOf("g")]);
  });

  it("u31_removing_the_selected_row_moves_the_roving_tabindex_to_the_first_row", async () => {
    const mounted = await mountRail([agent("a", "idle", "x"), agent("b", "idle", "x")]);
    mounted.rail.select("b");

    mounted.app.handlers["rail.tree"] = () => [agent("a", "idle", "x")];
    mounted.app.emit(event({ name: "rail.changed" }));
    await mounted.rail.settled();

    expect(tabbableRows()).toEqual([rowOf("a")]);
  });

  it("u31_typing_j_into_the_pane_never_reaches_the_rail", async () => {
    const { rail } = await mountRail(
      [agent("a", "idle", "x"), agent("b", "idle", "x")],
      [],
      undefined,
      undefined,
      { pane: focusableEmulator() },
    );

    rail.select("a");
    flush();
    const field = document.activeElement;

    press("j");

    expect(rail.selected()).toBe("a");
    expect(document.activeElement).toBe(field);
  });

  it("u31_arrow_down_into_the_pane_never_moves_the_rails_focus", async () => {
    const { rail } = await mountRail(
      [agent("a", "idle", "x"), agent("b", "idle", "x")],
      [],
      undefined,
      undefined,
      { pane: focusableEmulator() },
    );

    rail.select("a");
    flush();
    const field = document.activeElement;

    press("ArrowDown");

    await settled();

    expect(document.activeElement).toBe(field);
    expect(rowOf("a").tabIndex).toBe(0);
    expect(rowOf("b").tabIndex).toBe(-1);
  });

  it("u31_typing_j_into_a_drawer_never_reaches_the_rail", async () => {
    const { rail, connected } = await mountRail(
      [agent("a", "idle", "x"), agent("b", "idle", "x")],
      [],
      undefined,
      undefined,
      { drawer: true },
    );

    rail.select("a");
    connected.drawer.open(() => <input aria-label="field" />);
    flush();
    const field = screen.getByLabelText("field");
    field.focus();

    press("j");

    expect(rail.selected()).toBe("a");
    expect(document.activeElement).toBe(field);
  });

  it("u31_arrow_down_into_a_drawer_never_moves_the_rails_focus", async () => {
    const { connected } = await mountRail(
      [agent("a", "idle", "x"), agent("b", "idle", "x")],
      [],
      undefined,
      undefined,
      { drawer: true },
    );

    connected.drawer.open(() => <input aria-label="field" />);
    flush();
    const field = screen.getByLabelText("field");
    field.focus();

    press("ArrowDown");

    await settled();

    expect(document.activeElement).toBe(field);
    expect(rowOf("a").tabIndex).toBe(0);
    expect(rowOf("b").tabIndex).toBe(-1);
  });

  it("u31_the_rail_does_not_reorder", async () => {
    await mountRail([agent("first", "idle", "x", { order: 0 }), agent("last", "idle", "x", { order: 1 })]);
    rowOf("first").focus();

    press("ArrowDown");

    await settled();
    press("Enter");
    await settled();

    expect(screen.getAllByRole("treeitem").filter((row) => row.hasAttribute("data-id")).map((row) => row.querySelector(".name")?.textContent)).toEqual([
      "first",
      "last",
    ]);
  });

  it("u31_a_terminal_row_is_a_stop_for_arrow_navigation", async () => {
    await mountRail([agent("a", "idle", "x"), terminal("t")]);
    rowOf("a").focus();

    press("ArrowDown");

    await settled();

    expect(document.activeElement).toBe(rowOf("t"));
  });

  it("u31_a_plain_letter_key_inside_the_rail_does_nothing", async () => {
    const { rail } = await mountRail([agent("a", "idle", "x"), agent("b", "idle", "x")]);
    rowOf("a").focus();

    press("j");

    expect(document.activeElement).toBe(rowOf("a"));
    expect(rail.selected()).toBeNull();
  });

  it("u31_enter_with_no_rows_does_nothing", async () => {
    const { rail } = await mountRail([]);

    fireEvent.keyDown(screen.getByRole("tree"), { key: "Enter" });

    expect(rail.selected()).toBeNull();
  });

  it("u31_the_selected_row_stays_tabbable_after_an_arrow_press_elsewhere", async () => {
    const { rail } = await mountRail([agent("a", "idle", "x"), agent("b", "idle", "x"), agent("c", "idle", "x")]);
    fireEvent.click(rowOf("b"));
    await settled();
    // An arrow in a field elsewhere; with focus on the body it would move the clicked row (U6829b).
    const elsewhere = document.body.appendChild(document.createElement("input"));
    elsewhere.focus();

    press("ArrowDown");

    await settled();

    const tabbable = tabbableRows();
    expect(tabbable).toEqual([rowOf("b")]);
    expect(rail.selected()).toBe("b");
    elsewhere.remove();
  });

  it("u31_reselecting_the_same_row_after_an_arrow_move_keeps_it_tabbable", async () => {
    await mountRail([agent("a", "idle", "x"), agent("b", "idle", "x")]);
    fireEvent.click(rowOf("a"));
    await settled();
    press("ArrowDown");
    await settled();
    fireEvent.click(rowOf("a"));
    await settled();

    const tabbable = tabbableRows();
    expect(tabbable).toEqual([rowOf("a")]);
  });

  it("u31_a_selection_made_elsewhere_takes_over_the_roving_tabindex", async () => {
    const { rail } = await mountRail([agent("a", "idle", "x"), agent("b", "idle", "x")]);
    rowOf("a").focus();
    press("ArrowDown");
    await settled();

    rail.select("a");

    expect(rowOf("a").tabIndex).toBe(0);
    expect(rowOf("b").tabIndex).toBe(-1);
  });

  it("u31_a_row_removed_while_keyboard_focused_leaves_one_row_tabbable", async () => {
    const mounted = await mountRail([agent("a", "idle", "x"), agent("b", "idle", "x")]);
    rowOf("a").focus();
    press("ArrowDown");
    await settled();

    mounted.app.handlers["rail.tree"] = () => [agent("a", "idle", "x")];
    mounted.app.emit(event({ name: "rail.changed" }));
    await mounted.rail.settled();

    const tabbable = tabbableRows();

    expect(tabbable).toEqual([rowOf("a")]);
  });

  it("u31_arrow_down_prevents_the_default_action", async () => {
    await mountRail([agent("a", "idle", "x"), agent("b", "idle", "x")]);
    rowOf("a").focus();

    expect(press("ArrowDown")).toBe(false);
  });

  it("u31_enter_prevents_the_default_action", async () => {
    await mountRail([agent("a", "idle", "x")]);
    rowOf("a").focus();

    expect(press("Enter")).toBe(false);
  });

  it("u31_enter_selecting_a_row_shows_its_terminal", async () => {
    const { rail } = await mountRail(
      [agent("a", "idle", "x"), agent("b", "idle", "x")],
      [],
      undefined,
      undefined,
      { pane: focusableEmulator() },
    );

    rowOf("a").focus();
    press("ArrowDown");
    await settled();

    press("Enter");

    await settled();

    expect(rail.selected()).toBe("b");
    expect(document.querySelector(".pane-screen textarea")).not.toBeNull();
  });
});

it("u5645c_keyboard_skips_unavailable_rows", async () => {
  localStorage.clear();
  await mountRail([workstream("g"), agent("collapsed", "working", "x", { parent: "g" }),
    agent("a", "working", "x"), agent("z", "working", "x", { order: 1 })]);
  fireEvent.click(rowOf("g").querySelector('button[aria-label="Collapse"]')!);
  await settled();
  rowOf("a").focus();
  press("ArrowDown");
  await settled();
  expect(document.activeElement).toBe(rowOf("z"));
  press("ArrowUp");
  await settled();
  expect(document.activeElement).toBe(rowOf("a"));
  press("End");
  await settled();
  expect(document.activeElement).toBe(rowOf("z"));
  press("Home");
  await settled();
  expect(document.activeElement).toBe(document.querySelector('.rail-tree .section-head'));
  press("ArrowDown");
  await settled();
  expect(document.activeElement).toBe(rowOf("g"));
  press("ArrowRight");
  await settled();
  press("ArrowDown");
  await settled();
  press("ArrowDown");
  await settled();
  expect(document.activeElement).toBe(rowOf("collapsed"));
  press("ArrowLeft");
  await settled();
  expect(document.activeElement).toBe(rowOf("g"));
  // U7158: a letter finds no row; the focus stays.
  press("z");
  await settled();
  expect(document.activeElement).toBe(rowOf("g"));
});
