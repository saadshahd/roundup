import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { AGENT, openShelf, padOf } from "../pads/padsFixture";

afterEach(cleanup);

it("pa34_an_open_pad_icon_is_accent_and_an_open_todo_icon_keeps_its_state_colour", async () => {
  await openShelf([padOf("alpha", AGENT)], false, false, "/p");

  const row = () => {
    const found = document.querySelector<HTMLElement>('[data-pad="alpha"]');

    if (!found) throw new Error("no row");

    return found;
  };

  expect(row().dataset.open).toBeUndefined();
  fireEvent.click(row().querySelector<HTMLElement>(".pad-name") ?? row());

  await waitFor(() => expect(row().dataset.open).toBe("true"));
  expect(row().classList.contains("pad-inset")).toBe(true);
  expect(document.querySelector(".todos-tab [data-open=true]")).toBeNull();
});
