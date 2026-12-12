import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { Pad } from "@contracts/pad/Pad";
import { AGENT, openShelf, padOf, waitForReload } from "./padsFixture";

afterEach(cleanup);

const needing = (name: string, kind: "pick" | "read", why: string, at: number, home: string | null = null): Pad => ({ ...padOf(name, AGENT), home, need: { kind, why, by: AGENT, at } });

const plain = (name: string, updated: number, home: string | null = null, visibility: "shown" | "internal" = "shown"): Pad => ({ ...padOf(name, AGENT), updated_at: updated, home, visibility });

const forYou = () => [...document.querySelectorAll<HTMLElement>("[data-pad-need]")];

const countLine = () => document.querySelector<HTMLElement>(".pads-count-line")!;

const rows = () => [...document.querySelectorAll<HTMLElement>("[data-pad]")].map(row => row.dataset.pad);

const twenty = () => Array.from({ length: 20 }, (_, at) => plain(`other-${String(at).padStart(2, "0")}`, at, at % 2 === 0 ? AGENT.id : null));

it("pa5_two_needs_give_two_rows_newest_first_with_chip_name_and_why", async () => {
  await openShelf([needing("old", "read", "read the plan", 1), needing("new", "pick", "choose one", 2, AGENT.id), plain("quiet", 3)], false, false, "/p", { search: false });

  expect(forYou().map(row => row.dataset.padNeed)).toEqual(["new", "old"]);
  expect(forYou()[0]!.textContent).toContain("pick");
  expect(forYou()[0]!.textContent).toContain("choose one · auth-refactor");
  expect(forYou()[1]!.textContent).toContain("read");
});

it("pa5_a_root_pad_names_its_project", async () => {
  await openShelf([needing("root", "read", "look", 1)], false, false, "/p", { search: false });

  expect(forYou()[0]!.textContent).toContain("look · p");
});

it("pa5_a_click_opens_the_pad", async () => {
  await openShelf([needing("root", "read", "look", 1)], false, false, "/p", { search: false });
  fireEvent.click(forYou()[0]!);

  await waitFor(() => expect(document.querySelector("[data-drawer], .drawer")).not.toBeNull());
});

it("pa5_no_need_shows_nothing_waits_on_you", async () => {
  await openShelf([plain("quiet", 1)], false, false, "/p", { search: false });

  expect(screen.getByText("Nothing waits on you.")).not.toBeNull();
  expect(forYou()).toHaveLength(0);
});

it("pa5_a_cleared_need_leaves_the_section", async () => {
  const pad = needing("root", "read", "look", 1);
  const { app, state } = await openShelf([pad], false, false, "/p", { search: false });

  expect(forYou()).toHaveLength(1);
  state.pads[0] = { ...pad, need: undefined, revision: 2 };
  app.emit({ actor: AGENT, name: "pad.changed", data: { name: "root" } });
  await waitForReload(app);

  await waitFor(() => expect(forYou()).toHaveLength(0));
  expect(screen.getByText("Nothing waits on you.")).not.toBeNull();
});

it("pa6_two_needs_and_twenty_other_pads_give_two_rows_and_twenty_other_pads", async () => {
  await openShelf([needing("a", "pick", "x", 1), needing("b", "read", "y", 2), ...twenty()], false, false, "/p", { search: false });

  expect(forYou()).toHaveLength(2);
  expect(countLine().textContent).toContain("20 other Pads");
  expect(rows()).toEqual([]);
});

it("pa6_a_click_on_the_line_shows_the_field_and_every_other_pad_newest_first", async () => {
  await openShelf(twenty(), false, false, "/p", { search: false });
  fireEvent.click(countLine());

  expect(screen.getByPlaceholderText("Find a Pad by name or Workstream")).not.toBeNull();
  expect(rows()).toEqual(twenty().toReversed().map(pad => pad.name));
});

it("pa6_typing_a_workstream_name_finds_its_pads", async () => {
  await openShelf([plain("alpha", 1, AGENT.id), plain("beta", 2)], false, false, "/p", { search: false });
  fireEvent.click(countLine());
  fireEvent.input(screen.getByPlaceholderText("Find a Pad by name or Workstream"), { target: { value: "AUTH-ref" } });

  await waitFor(() => expect(rows()).toEqual(["alpha"]));
});

it("pa6_esc_or_a_second_click_hides_the_field_and_rows", async () => {
  await openShelf([plain("alpha", 1)], false, false, "/p", { search: false });
  fireEvent.click(countLine());
  expect(rows()).toEqual(["alpha"]);
  fireEvent.keyDown(screen.getByPlaceholderText("Find a Pad by name or Workstream"), { key: "Escape" });
  await waitFor(() => expect(rows()).toEqual([]));
  fireEvent.click(countLine());
  expect(rows()).toEqual(["alpha"]);
  fireEvent.click(countLine());
  expect(screen.queryByPlaceholderText("Find a Pad by name or Workstream")).toBeNull();
  expect(rows()).toEqual([]);
});

it("pa6_an_internal_pad_shows_internal_after_its_workstream", async () => {
  await openShelf([plain("hidden", 1, AGENT.id, "internal")], false, false, "/p", { search: false });
  fireEvent.click(countLine());

  expect(document.querySelector(".pads-row-meta")!.textContent).toBe("auth-refactor · internal");
});
