import { cleanup, fireEvent, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import { onExtensionSettingsRequest } from "../state/settingsRequest";
import { agent } from "../testing/nodes";
import { copy } from "./copy";
import { mountRail, tabbableRows } from "./railFixture";

afterEach(cleanup);

const extension: RailNode = { id: "ext:/hum", name: "hum", parent: null, order: 1, kind: "extension", state: "running", health: null, panel: true };

const mount = () => mountRail([agent("a", "idle", "ok", { name: "alpha", order: 0 }), extension]);

const extensionRow = () => {
  const row = document.querySelector<HTMLElement>('[data-extension="true"]');

  if (row === null) throw new Error("no extension row");

  return row;
};

it("rra6_an_extension_row_opens_its_menu", async () => {
  const { app } = await mount();

  fireEvent.contextMenu(extensionRow(), { clientX: 10, clientY: 20 });

  const menu = app.shownMenus.at(-1);

  if (menu === undefined) throw new Error("no menu shown");

  const items = menu.items.filter(item => item.id !== "separator");

  expect([menu.x, menu.y]).toEqual([10, 20]);
  expect(items.map(item => item.label)).toEqual([copy.extensionSettings]);

  const asked: string[] = [];
  const stop = onExtensionSettingsRequest(dir => asked.push(dir));
  await app.pickMenu(copy.extensionSettings);
  stop();
  expect(asked).toEqual(["/hum"]);
});

it("rra6_an_extension_row_shows_no_hover_icons", async () => {
  await mount();
  const row = extensionRow();

  fireEvent.pointerEnter(row);

  expect(row.querySelector(".row-icons")).toBeNull();
  expect(within(row).queryAllByRole("button")).toHaveLength(0);
  expect(row.querySelectorAll("[tabindex]:not([tabindex='-1'])").length).toBeLessThanOrEqual(1);
  expect(tabbableRows().filter(each => row.contains(each) && each !== row)).toEqual([]);
});

it("rra6_f2_on_an_extension_row_does_not_block_rename", async () => {
  await mount();
  const row = extensionRow();

  row.focus();
  fireEvent.keyDown(row, { key: "F2" });

  const alpha = document.querySelector<HTMLElement>('[data-id="a"]');

  if (alpha === null) throw new Error("no agent row");

  alpha.focus();
  fireEvent.keyDown(alpha, { key: "F2" });

  expect(document.querySelector('[data-id="a"] input, input[aria-label]')).not.toBeNull();
});
