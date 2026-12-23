import { makeEventListener } from "@solid-primitives/event-listener";
import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import { agent, terminal, workstream } from "../testing/nodes";
import { mountRail, railCallsTo, rowOf, settled } from "./railFixture";

afterEach(cleanup);

const kinds = [workstream, (id: string) => agent(id, "idle", "ready"), terminal];

it.each(kinds)("u3787c_each_list_selects_only_visible_rows_%#", async make => {
  const { rail, app, connected } = await mountRail(["Alpha", "Beta", "Gamma", "Delta", "終 e\u0301 😀"].map((id, order) => ({ ...make(`row-${order}`), name: id, order })));
  const selected = () => [...document.querySelectorAll<HTMLElement>(".rail-row[data-selected]")].map(row => row.querySelector(".name")?.textContent);
  const before = app.calls.length;
  fireEvent.click(rowOf("Alpha"), { metaKey: true });
  await waitFor(() => expect(selected()).toEqual(["Alpha"]));
  fireEvent.click(rowOf("Beta"), { metaKey: true });
  await waitFor(() => expect(selected()).toEqual(["Alpha", "Beta"]));
  fireEvent.click(rowOf("Delta"), { shiftKey: true });
  await waitFor(() => expect(selected()).toEqual(["Alpha", "Beta", "Gamma", "Delta"]));
  fireEvent.click(rowOf("Gamma"), { metaKey: true });
  await waitFor(() => expect(selected()).toEqual(["Alpha", "Beta", "Delta"]));
  fireEvent.click(rowOf("終 e\u0301 😀"), { metaKey: true, shiftKey: true });
  await waitFor(() => expect(selected()).toEqual(["Alpha", "Beta", "Gamma", "Delta", "終 e\u0301 😀"]));
  fireEvent.click(rowOf("Beta"), { metaKey: true });
  await waitFor(() => expect(selected()).toEqual(["Alpha", "Gamma", "Delta", "終 e\u0301 😀"]));
  rowOf("Alpha").focus();
  fireEvent.keyDown(rowOf("Alpha"), { key: "a", metaKey: true });
  await waitFor(() => expect(selected()).toHaveLength(5));
  fireEvent.keyDown(rowOf("Alpha"), { key: "a", metaKey: true });
  await waitFor(() => expect(selected()).toEqual([]));
  expect(rail.selected()).toBeNull();
  expect(connected.drawer.content()).toBeNull();
  expect(app.calls.slice(before)).toEqual([]);
});

it.each(kinds.flatMap(make => ["F2", "double-click"].map(open => ({ make, open }))))("u3787c_escape_restores_the_name_%#", async ({ make, open }) => {
  const { app, connected } = await mountRail([make("Original")]);
  const row = rowOf("Original");
  row.focus();

  if (open === "F2") fireEvent.keyDown(row, { key: "F2" });
  else fireEvent.dblClick(row);
  const field = screen.getByRole<HTMLInputElement>("textbox", { name: "Name" });
  await waitFor(() => expect(document.activeElement).toBe(field));
  fireEvent.input(field, { target: { value: "  e\u0301 🧭 終  " } });
  const underlying = vi.fn();
  const stopUnderlying = makeEventListener(document, "keydown", underlying);

  try { fireEvent.keyDown(field, { key: "Escape" }); }
  finally { stopUnderlying(); }

  await waitFor(() => expect(document.activeElement).toBe(rowOf("Original")));
  expect(underlying).not.toHaveBeenCalled();
  expect(railCallsTo(app, "rail.rename")).toEqual([]);
  expect(connected.drafts.list().map(draft => draft.value.text)).toEqual(["  e\u0301 🧭 終  "]);
  fireEvent.keyDown(rowOf("Original"), { key: "F2" });
  expect(screen.getByRole<HTMLInputElement>("textbox", { name: "Name" }).value).toBe("  e\u0301 🧭 終  ");
});

it.each(kinds)("u3787c_each_list_navigates_visible_rows_%#", async make => {
  const { rail } = await mountRail(["Alpha", "Beta", "Gamma", "Delta", "終 e\u0301 😀"].map((name, order) => ({ ...make(`row-${order}`), name, order })));

  fireEvent.click(rowOf("Beta"));
  await settled();

  const press = async (name: string, key: string, expected: string) => {
    rowOf(name).focus();
    fireEvent.keyDown(rowOf(name), { key });
    await waitFor(() => expect(document.activeElement).toBe(rowOf(expected)));
  };

  const heading = screen.getByRole("tree", { name: "Rail" }).querySelector<HTMLElement>(".section-head")!;
  rowOf("Gamma").focus();
  fireEvent.keyDown(rowOf("Gamma"), { key: "Home" });
  await settled();
  expect(document.activeElement).toBe(heading);
  rowOf("Alpha").focus();
  fireEvent.keyDown(rowOf("Alpha"), { key: "ArrowUp" });
  await settled();
  expect(document.activeElement).toBe(heading);
  await press("Alpha", "End", "終 e\u0301 😀");
  await press("終 e\u0301 😀", "ArrowDown", "終 e\u0301 😀");
  await press("終 e\u0301 😀", "ArrowUp", "Delta");
  await press("Delta", "ArrowDown", "終 e\u0301 😀");
  fireEvent.keyDown(rowOf("終 e\u0301 😀"), { key: "a", metaKey: true });
  await waitFor(() => expect(document.querySelectorAll(".rail-row[data-selected]")).toHaveLength(5));
  await press("終 e\u0301 😀", "G", "終 e\u0301 😀");
  expect(document.querySelectorAll(".rail-row[data-selected]")).toHaveLength(5);
  expect(rail.selected()).toBe("row-1");
});

it("u3787c_a_rail_range_with_nothing_selected_starts_at_the_top_and_skips_folded_rows", async () => {
  await mountRail([workstream("group"), agent("hidden", "idle", "ready", { parent: "group" }), ...["Alpha", "Beta", "Gamma", "Delta", "End"].map((name, order) => agent(`node-${order}`, "idle", "ready", { name, order: order + 1 }))]);
  fireEvent.click(screen.getByRole("button", { name: "Collapse" }));
  await waitFor(() => expect(document.querySelector('.rail-row[data-id="hidden"]')).toBeNull());
  fireEvent.click(rowOf("Gamma"), { shiftKey: true });
  await waitFor(() => expect([...document.querySelectorAll(".rail-row[data-selected] .name")].map(row => row.textContent)).toEqual(["group", "Alpha", "Beta", "Gamma"]));
  fireEvent.keyDown(rowOf("Gamma"), { key: "a", metaKey: true });
  await waitFor(() => expect([...document.querySelectorAll(".rail-row[data-selected] .name")].map(row => row.textContent)).toEqual(["group", "Alpha", "Beta", "Gamma", "Delta", "End"]));
});
