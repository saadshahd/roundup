import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { copy } from "./copy";
import { AGENT, openShelf, openWalk, padOf } from "./padsFixture";

afterEach(cleanup);

it("pa9b_a_kept_pad_shows_the_kept_chip_after_the_title_and_a_click_unkeeps", async () => {
  const { app, state } = await openShelf([{ ...padOf("note", AGENT, "text"), kept: true }], false, false, "/p", { search: false });
  const calls: unknown[] = [];

  app.handlers["pad.keep"] = (params) => {
    calls.push(params);
    state.pads = state.pads.map(pad => ({ ...pad, kept: params.kept }));

    return padOf("note", AGENT);
  };

  await openWalk("note");

  const chip = await screen.findByRole("button", { name: "Kept" });

  expect(document.querySelector(".pad-keep")).toBeNull();
  fireEvent.click(chip);

  await waitFor(() => expect(calls).toEqual([{ name: "note", kept: false }]));
});

it("pa9b_an_unkept_pad_shows_keep_whose_tooltip_holds_the_leave_line_and_a_click_keeps", async () => {
  const { app } = await openShelf([{ ...padOf("note", AGENT, "text"), home: AGENT.id }, padOf("root", AGENT, "text")], false, false, "/p", { search: false });
  const calls: unknown[] = [];

  app.handlers["pad.keep"] = (params) => {
    calls.push(params);

    return padOf("note", AGENT);
  };

  await openWalk("note");

  const chip = await screen.findByRole("button", { name: "Keep" });

  expect(document.getElementById(chip.getAttribute("aria-describedby") ?? "")?.textContent).toBe(copy.leavesWhenSettles("auth-refactor"));

  fireEvent.click(chip);
  await waitFor(() => expect(calls).toEqual([{ name: "note", kept: true }]));
});
