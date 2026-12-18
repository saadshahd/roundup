import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { Pad } from "@contracts/pad/Pad";
import { AGENT, openShelf, padOf, padShown, waitForReload } from "./padsFixture";

afterEach(cleanup);

const NAME = "Smart Rail Collapse: Pick a Draft";

const spine = () => document.querySelector<HTMLElement>(".pad-spine");

const dot = () => spine()?.querySelector("[data-pad-spine-need]") ?? null;

const openNeeding = async () => {
  const pad: Pad = { ...padOf(NAME, AGENT), need: { kind: "pick", why: "choose one", by: AGENT, at: 1 } };
  const shelf = await openShelf([pad], false, false, "/p", { search: false });
  const row = document.querySelector<HTMLElement>("[data-pad-need]");

  if (!row) throw new Error("no For you row");
  fireEvent.click(row);
  await padShown();

  return { ...shelf, pad };
};

it("pa8c_the_shut_spine_writes_no_name_and_still_names_the_pad_to_a_screen_reader", async () => {
  await openNeeding();
  fireEvent.click(spine() ?? document.body);

  await waitFor(() => expect(screen.getByRole("button", { name: NAME, expanded: false })).toBe(spine()));
  expect(spine()?.textContent).toBe("");
});

it("pa8c_the_spine_dot_shows_while_the_pad_needs_the_user_and_goes_when_the_need_clears", async () => {
  const { app, state, pad } = await openNeeding();

  fireEvent.click(spine() ?? document.body);
  await waitFor(() => expect(spine()?.getAttribute("aria-expanded")).toBe("false"));
  expect(dot()).not.toBeNull();

  const { need: _need, ...cleared } = pad;

  state.pads[0] = { ...cleared, revision: 2 };
  app.emit({ actor: AGENT, name: "pad.changed", data: { name: NAME } });
  await waitForReload(app);

  await waitFor(() => expect(dot()).toBeNull());
});
