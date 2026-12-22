import { cleanup, fireEvent, waitFor, screen } from "@solidjs/testing-library";
import { afterEach, describe, expect, it } from "vitest";
import { openPad, openShelf, padOf } from "./padsFixture";
import { USER } from "./owner";

afterEach(cleanup);

describe("u431 the Drawer's head", () => {
  it("u431_toolbar_is_one_row_with_titles", async () => {
    await openShelf([padOf("auth-notes", USER, "x")]);
    await openPad("auth-notes");

    const buttons = await waitFor(() => {
      const found = [...document.querySelectorAll<HTMLButtonElement>(".milkdown-top-bar .top-bar-item, .milkdown-top-bar .top-bar-heading-button")];

      expect(found.length).toBeGreaterThan(0);

      return found;
    });

    for (const button of buttons.filter(button => !button.title)) {
      fireEvent.keyDown(document, { key: "Tab" });
      button.focus();
      const tooltip = await screen.findByRole("tooltip", { name: button.getAttribute("aria-label")! });
      expect(tooltip.textContent).toBe(button.getAttribute("aria-label"));
      button.blur();
      await waitFor(() => expect(screen.queryByRole("tooltip")).toBeNull());
    }
  });
});
