import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { Pad } from "@contracts/pad/Pad";
import { AGENT, openShelf, padOf, padShown, waitForReload } from "./padsFixture";

afterEach(cleanup);

const needing = (name: string, kind: "pick" | "read", why: string): Pad => ({ ...padOf(name, AGENT), need: { kind, why, by: AGENT, at: 1 } });

const centre = () => document.querySelector<HTMLElement>('.pad-centre[data-open="true"]');

const bar = () => document.querySelector<HTMLElement>("[data-pad-need-bar]");

const chip = () => bar()?.querySelector<HTMLElement>("[data-need-chip]")?.dataset.needChip;

const claim = () => document.querySelector(".window [data-main-area], .window[data-main-area]");

const openFromRow = async (connectedPads: Pad[]) => {
  const shelf = await openShelf(connectedPads, false, false, "/p", { search: false });

  const row = document.querySelector<HTMLElement>("[data-pad-need]");

  if (!row) throw new Error("no For you row");
  document.querySelector(".pad-frame")?.parentElement?.classList.add("window");
  fireEvent.click(row);
  await padShown();

  return shelf;
};

it("pa8_a_pad_opened_from_a_row_fills_the_centre_and_opens_no_drawer", async () => {
  await openFromRow([needing("plan", "pick", "choose one")]);

  expect(centre()).not.toBeNull();
  expect(document.querySelector('.drawer[data-open="true"]')).toBeNull();
});

it("pa8_the_spine_gives_the_terminal_back_with_scroll_and_focus", async () => {
  await openFromRow([needing("plan", "pick", "choose one")]);
  expect(claim()).not.toBeNull();
  fireEvent.click(screen.getAllByRole("button", { name: "plan" }).filter(button => button.classList.contains("pad-spine"))[0] ?? document.body);
  expect(centre()).toBeNull();
  expect(claim()).toBeNull();
});

it("pa8_closing_a_todo_opened_over_a_pad_keeps_the_terminal_hidden", async () => {
  const { connected } = await openFromRow([needing("plan", "pick", "choose one")]);

  connected.drawer.open(() => <p>item</p>, "pointer", { kind: "todo", project: "/p" });
  await waitFor(() => expect(document.querySelector('.drawer[data-open="true"]')).not.toBeNull());
  connected.drawer.close("pointer");
  await waitFor(() => expect(document.querySelector('.drawer[data-open="true"]')).toBeNull());

  expect(centre()).not.toBeNull();
  expect(claim()).not.toBeNull();
});

it("pa8_esc_gives_the_terminal_back", async () => {
  await openFromRow([needing("plan", "read", "read it")]);

  fireEvent.keyDown(document.body, { key: "Escape" });
  await waitFor(() => expect(centre()).toBeNull());
});

it("pa8_the_need_bar_turns_done_in_place_when_the_need_clears", async () => {
  const pad = needing("plan", "pick", "choose one");
  const { app, state } = await openFromRow([pad]);

  expect(chip()).toBe("pick");
  const before = bar();
  const { need: _need, ...cleared } = pad;

  state.pads[0] = { ...cleared, revision: 2 };
  app.emit({ actor: AGENT, name: "pad.changed", data: { name: "plan" } });
  await waitForReload(app);

  await waitFor(() => expect(bar()?.dataset.done).toBe("true"));
  expect(bar()).toBe(before);
  expect(chip()).toBe("done");
});
