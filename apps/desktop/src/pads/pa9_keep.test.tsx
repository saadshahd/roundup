import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { AGENT, openShelf, openWalk, padOf } from "./padsFixture";

afterEach(cleanup);

it("pa9_a_kept_pad_shows_kept_and_unkeeps", async () => {
  const { app, state } = await openShelf([{ ...padOf("note", AGENT, "text"), kept: true }], false, false, "/p", { search: false });
  const calls: unknown[] = [];

  app.handlers["pad.keep"] = (params) => {
    calls.push(params);
    state.pads = state.pads.map(pad => ({ ...pad, kept: params.kept }));

    return padOf("note", AGENT);
  };

  await openWalk("note");

  expect(await screen.findByText("Kept")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Unkeep" }));

  await waitFor(() => expect(calls).toEqual([{ name: "note", kept: false }]));
});

it("pa9_an_unkept_pad_shows_keep_and_its_leave_line", async () => {
  const { app } = await openShelf([{ ...padOf("note", AGENT, "text"), home: AGENT.id }, padOf("root", AGENT, "text")], false, false, "/p", { search: false });
  const calls: unknown[] = [];

  app.handlers["pad.keep"] = (params) => {
    calls.push(params);

    return padOf("note", AGENT);
  };

  await openWalk("note");

  expect(await screen.findByText("Leaves when auth-refactor settles, unless you keep it.")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Keep" }));
  await waitFor(() => expect(calls).toEqual([{ name: "note", kept: true }]));

  cleanup();
  await openShelf([padOf("root", AGENT, "text")], false, false, "/p", { search: false });
  await openWalk("root");

  expect(await screen.findByText("Leaves after 14 days unopened, unless you keep it.")).toBeTruthy();
});
