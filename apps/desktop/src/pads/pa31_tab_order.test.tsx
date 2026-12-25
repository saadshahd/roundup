import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { Pad } from "@contracts/pad/Pad";
import { AGENT, openShelf, padOf, waitForReload } from "./padsFixture";

afterEach(cleanup);

const needing = (name: string, kind: "pick" | "read", why: string, at: number): Pad => ({ ...padOf(name, AGENT), need: { kind, why, by: AGENT, at } });

const plain = (name: string, updated: number, home: string | null = null): Pad => ({ ...padOf(name, AGENT), updated_at: updated, home });

const needs = () => [...document.querySelectorAll<HTMLElement>("[data-pad-need]")].map(row => row.dataset.padNeed);

const rows = () => [...document.querySelectorAll<HTMLElement>("[data-pad]")].map(row => row.dataset.pad);

it("pa31_two_needs_show_newest_first_above_the_search_and_every_other_pad_newest_first", async () => {
  await openShelf([needing("old", "read", "read it", 1), needing("new", "pick", "choose", 2), plain("a", 3), plain("b", 4)], false, false, "/p");

  expect(needs()).toEqual(["new", "old"]);
  expect(rows().filter(name => name === "a" || name === "b")).toEqual(["b", "a"]);
  expect(screen.getByRole("searchbox")).not.toBeNull();
});

it("pa31_five_needs_show_three_and_a_fold_holds_the_rest", async () => {
  await openShelf([1, 2, 3, 4, 5].map(at => needing(`n${at}`, "read", "x", at)), false, false, "/p");

  expect(needs()).toEqual(["n5", "n4", "n3"]);
  fireEvent.click(screen.getByRole("button", { name: /2 more need you/ }));
  await waitFor(() => expect(needs()).toHaveLength(5));
});

it("pa31_no_need_leaves_no_line_and_a_cleared_need_leaves_the_tab", async () => {
  const pad = needing("root", "read", "look", 1);
  const { app, state } = await openShelf([pad], false, false, "/p");
  const { need: _need, ...cleared } = pad;

  expect(needs()).toEqual(["root"]);
  state.pads[0] = { ...cleared, revision: 2 };
  app.emit({ actor: AGENT, name: "pad.changed", data: { name: "root" } });
  await waitForReload(app);

  await waitFor(() => expect(needs()).toEqual([]));
});

it("pa32_typing_a_workstream_name_finds_its_pads_and_the_needs_stay", async () => {
  await openShelf([needing("n", "read", "x", 9), plain("alpha", 1, AGENT.id), plain("beta", 2)], false, false, "/p");
  fireEvent.input(screen.getByRole("searchbox"), { target: { value: "AUTH-ref" } });

  await waitFor(() => expect(rows().filter(name => name === "alpha" || name === "beta")).toEqual(["alpha"]));
  expect(needs()).toEqual(["n"]);
});
