import { screen, within } from "@solidjs/testing-library";
import { expect, it } from "vitest";
import { copy } from "./copy";
import { mountGuest, knockOf, shareCopy } from "./guestFixture";

it("sh30_an_accepted_knock_shows_the_shared_rows", async () => {
  await mountGuest({ "share.open": () => knockOf({ state: "accepted" }), "share.copy": () => shareCopy });
  const rows = within(await screen.findByRole("region", { name: shareCopy.snapshot.name }));
  expect(rows.getAllByRole("button").map(button => button.getAttribute("aria-label"))).toEqual([copy.openTerminal("alpha")]);
});

it("sh30_no_accepted_knock_shows_no_shared_rows", async () => {
  const { calls } = await mountGuest({ "share.open": () => knockOf({ state: "waiting" }) });
  await screen.findByRole("region", { name: copy.knockTitle("Audit") });
  expect(screen.queryByRole("region", { name: shareCopy.snapshot.name })).toBeNull();
  expect(calls("share.copy")).toBe(0);
});
