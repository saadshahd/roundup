import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { agent, workstream } from "../testing/nodes";
import { saveViewer, viewer } from "../resize/viewer";
import { menuProbe } from "../testing/menuProbe";
import { mountRail, rowOf } from "./railFixture";

const band = () => {
  const found = document.querySelector<HTMLElement>(".rail-later");

  if (!found) throw new Error("no Later band");

  return found;
};

const laterRow = (id: string) => {
  const found = band().querySelector<HTMLElement>(`[data-id="${id}"]`);

  if (!found) throw new Error(`no Later row ${id}`);

  return found;
};

afterEach(() => { cleanup(); localStorage.clear(); saveViewer({ later: false }); });

const names = () => [...band().querySelectorAll<HTMLElement>(".rail-row")].map(row => row.dataset.id);

const nodes = () => [
  workstream("active", { order: 0 }),
  agent("second", "done", "", { order: 2, later: true }),
  agent("first", "done", "", { order: 1, later: true }),
  agent("child", "done", "", { parent: "first", order: 0 }),
  agent("live", "needs-you", "ask", { order: 3 }),
];

it("rlt4_an_empty_later_renders_no_band", async () => {
  await mountRail([workstream("active", { order: 0 }), agent("live", "done", "", { order: 1 })]);

  expect(document.querySelector(".rail-later")).toBeNull();
});

it("rlt4_opening_the_band_lists_deferred_roots_in_order", async () => {
  await mountRail(nodes());

  const placed = band();

  expect(placed.closest(".rail-scroll")).toBeNull();
  expect(placed.parentElement?.nextElementSibling?.classList.contains("rail-actions")).toBe(true);
  expect(names()).toEqual([]);
  saveViewer({ later: true });
  await waitFor(() => expect(names()).toEqual(["first", "child", "second"]));
});

it("rlt1_the_row_and_multi_select_menus_offer_the_move_on_root_items_and_agents", async () => {
  const { app } = await mountRail([...nodes(), workstream("nested", { parent: "active", order: 0 }), agent("inner", "needs-you", "ask", { parent: "active", order: 1 })]);

  fireEvent.contextMenu(rowOf("live"));
  expect(menuProbe.shown?.map(item => item.id)).toContain("move-to-later");
  await app.closeMenu();
  fireEvent.contextMenu(rowOf("inner"));
  expect(menuProbe.shown?.map(item => item.id)).toContain("move-to-later");
  await app.closeMenu();
  fireEvent.contextMenu(rowOf("nested"));
  expect(menuProbe.shown?.map(item => item.id) ?? []).not.toContain("move-to-later");
  await app.closeMenu();
  saveViewer({ later: true });
  await waitFor(() => expect(names()).toContain("child"));
  fireEvent.contextMenu(laterRow("child"));
  expect(menuProbe.shown?.map(item => item.id) ?? []).not.toContain("move-to-later");
  await app.closeMenu();
  fireEvent.contextMenu(laterRow("first"));
  expect(menuProbe.shown?.map(item => item.id)).toContain("move-back-from-later");
  await app.closeMenu();
});

it("rlt4_a_deferred_agent_under_an_active_parent_leaves_it_for_the_band", async () => {
  await mountRail([...nodes(), agent("inner", "needs-you", "ask", { parent: "active", order: 0, later: true })]);

  expect(document.querySelector(".rail-scroll [data-id=\"inner\"]")).toBeNull();
  saveViewer({ later: true });
  await waitFor(() => expect(names()).toEqual(["first", "child", "second", "inner"]));
});

it("rlt3_search_and_a_link_select_a_deferred_agent_and_open_the_band", async () => {
  const { rail } = await mountRail(nodes());

  expect(viewer().later).toBe(false);
  rail.select("child");
  await waitFor(() => expect(names()).toContain("child"));
  expect(viewer().later).toBe(true);
});

it("rlt3_selecting_a_deferred_node_keeps_it_deferred", async () => {
  const { rail } = await mountRail(nodes());

  rail.select("second");
  await waitFor(() => expect(names()).toContain("second"));
  expect(rail.nodes.find(node => node.id === "second")?.later).toBe(true);
  expect(band().contains(laterRow("second"))).toBe(true);
});

it("rlt2_the_dock_badge_and_tab_mark_ignore_deferred_agents", async () => {
  const { app } = await mountRail([agent("live", "needs-you", "ask", { order: 0 }), agent("later", "needs-you", "ask", { order: 1, later: true })]);

  expect(app.badges.at(-1)).toBe(1);
});
