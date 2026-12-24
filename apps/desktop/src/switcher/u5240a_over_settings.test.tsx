import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { openTabs, rowSelected } from "../header/stripFixture";
import { agent } from "../testing/nodes";
import { field, rows, switcherKey, typeQuery } from "./switcherFixture";

afterEach(() => { cleanup(); localStorage.clear(); });

const openOverSettings = async () => {
  await openTabs({ api: [agent("a1", "idle", "x", { name: "Ann" }), agent("a2", "idle", "x", { name: "Bob", order: 1 })] });
  fireEvent.click(screen.getByRole("treeitem", { name: /Ann/ }));
  await waitFor(() => expect(rowSelected("a1")).toBe("true"));
  fireEvent.keyDown(window, { key: ",", code: "Comma", metaKey: true });
  await screen.findByRole("region", { name: "Settings" });
  switcherKey("P", { code: "KeyP", metaKey: true, shiftKey: true });
  await waitFor(() => expect(document.activeElement).toBe(field()));
};

it("u5240a_the_switcher_takes_letters_over_settings", async () => {
  await openOverSettings();
  expect(field()?.closest("[inert], .centre")).toBeNull();
  await typeQuery("bo");
  expect(rows()).toEqual(["Bob"]);
});

it("u7707f_the_selected_agent_is_listed_while_settings_cover_it", async () => {
  await openOverSettings();
  expect(rows()).toEqual(expect.arrayContaining(["Ann", "Bob"]));
});
