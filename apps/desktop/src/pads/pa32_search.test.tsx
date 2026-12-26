import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { createRoot } from "solid-js";
import { afterEach, expect, it } from "vitest";
import type { Pad } from "@contracts/pad/Pad";
import { provideFocusTarget } from "../keys/focus";
import { archivedOf, found, openArchive } from "./archiveFixture";
import { copy } from "./copy";
import { AGENT, padOf } from "./padsFixture";

afterEach(cleanup);

const needing = (name: string): Pad => ({ ...padOf(name, AGENT), need: { kind: "read", why: "look", by: AGENT, at: 9 } });

const plain = (name: string, updated: number, home: string | null = null): Pad => ({ ...padOf(name, AGENT), updated_at: updated, home });

const type = (value: string) => fireEvent.input(screen.getByRole("searchbox"), { target: { value } });

const key = (name: string, target: Element = screen.getByRole("searchbox")) => fireEvent.keyDown(target, { key: name });

const plainRows = () => [...document.querySelectorAll<HTMLElement>("[data-pad]:not([data-pad-need])")].map(row => row.dataset.pad);

const archivedRows = () => [...document.querySelectorAll<HTMLElement>("[data-pad-archived]")].map(row => row.dataset.padArchived);

const needs = () => [...document.querySelectorAll<HTMLElement>("[data-pad-need]")].map(row => row.dataset.padNeed);

it("pa32_typing_filters_pads_and_archived_by_name_or_workstream_ignoring_case", async () => {
  await openArchive([plain("alpha", 1, AGENT.id), plain("beta", 2), plain("Gamma", 3)], [archivedOf("alphabet"), archivedOf("zeta", { home: "w", home_name: "Auth-Ref" }), archivedOf("other")]);

  type("ALPHA");
  await waitFor(() => expect(plainRows()).toEqual(["alpha"]));
  expect(archivedRows()).toEqual(["alphabet"]);

  type("auth-ref");
  await waitFor(() => expect(plainRows()).toEqual(["alpha"]));
  expect(archivedRows()).toEqual(["zeta"]);

  type("gamma");
  await waitFor(() => expect(plainRows()).toEqual(["Gamma"]));
});

it("pa32_needs_stay_still_while_typing", async () => {
  await openArchive([needing("n"), plain("alpha", 1)], []);
  type("alpha");
  await waitFor(() => expect(plainRows()).toEqual(["alpha"]));
  expect(needs()).toEqual(["n"]);

  type("nothing-here");
  await waitFor(() => expect(plainRows()).toEqual([]));
  expect(needs()).toEqual(["n"]);
});

it("pa32_archived_matches_show_with_no_fold", async () => {
  await openArchive([plain("live", 1)], [archivedOf("gone"), archivedOf("other")]);

  expect(screen.getByRole("button", { name: "2 archived" }).getAttribute("aria-expanded")).toBe("false");
  expect(archivedRows()).toEqual([]);
  type("gone");

  await waitFor(() => expect(archivedRows()).toEqual(["gone"]));
  expect(screen.queryByRole("button", { name: /archived/ })).toBeNull();
  expect(screen.getByText(copy.archived(1))).toBeDefined();
});

it("pa32_no_match_says_so_with_the_words", async () => {
  await openArchive([plain("live", 1)], [archivedOf("gone")]);
  type("  zebra ");

  await screen.findByText("No Pad matches “zebra”.");
  expect(plainRows()).toEqual([]);
  expect(archivedRows()).toEqual([]);
});

it("pa32_enter_opens_the_first_result_and_restores_an_archived_one_first", async () => {
  const world = await openArchive([plain("alpha", 1)], [archivedOf("alpine"), archivedOf("beta")]);

  type("alp");
  await waitFor(() => expect(document.querySelector('[data-pad="alpha"]')?.hasAttribute("data-pad-first")).toBe(true));
  key("Enter");
  await waitFor(() => expect(world.connected.padCentre.current()?.name).toBe("alpha"));
  expect(world.restored).toEqual([]);

  type("beta");
  await waitFor(() => expect(plainRows()).toEqual([]));
  expect(document.querySelector('[data-pad-archived="beta"]')?.hasAttribute("data-pad-first")).toBe(true);
  key("Enter");

  await waitFor(() => expect(world.restored).toEqual(["op-beta"]));
  await waitFor(() => expect(world.connected.padCentre.current()?.name).toBe("beta"));
});

it("pa32_down_and_up_walk_every_row_and_fold_and_back_to_the_field", async () => {
  await openArchive([needing("n"), plain("a", 2), plain("b", 1)], [archivedOf("gone")]);
  const field = screen.getByRole("searchbox");
  const section = found(document.querySelector(".pads-tab"));
  const stops = () => [...section.querySelectorAll<HTMLElement>("[data-pad-stop]")];
  const down = () => key("ArrowDown", document.activeElement ?? field);
  const up = () => key("ArrowUp", document.activeElement ?? field);

  field.focus();
  const order = stops();

  expect(order.map(stop => stop.dataset.padNeed ?? stop.getAttribute("role") ?? stop.textContent)).toEqual(["n", "searchbox", "a", "b", "1 archived"]);

  for (const stop of order.slice(1)) {
    if (stop !== field) down();
    expect(document.activeElement).toBe(stop);
  }

  up();
  expect(document.activeElement).toBe(order[3]);
  up(); up();
  expect(document.activeElement).toBe(field);
  up();
  expect(document.activeElement).toBe(order[0]);
});

it("pa32_esc_clears_the_words_then_moves_to_the_tab", async () => {
  const tabs = document.createElement("div");
  const tab = document.createElement("button");

  tab.setAttribute("aria-selected", "true");
  tabs.append(tab);
  document.body.append(tabs);
  createRoot(() => provideFocusTarget("shelf.tabs", tabs));
  await openArchive([plain("alpha", 1), plain("beta", 2)], []);
  const field = screen.getByRole<HTMLInputElement>("searchbox");

  field.focus();
  type("alpha");
  await waitFor(() => expect(plainRows()).toEqual(["alpha"]));
  key("Escape");

  await waitFor(() => expect(plainRows()).toEqual(["beta", "alpha"]));
  expect(field.value).toBe("");
  expect(document.activeElement).toBe(field);
  key("Escape");
  expect(document.activeElement).toBe(tab);
  tabs.remove();
});
