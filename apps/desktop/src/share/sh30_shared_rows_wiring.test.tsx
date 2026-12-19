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

const refusal = new Error("not found: the owner has not pushed yet");

const unpushed = () => {
  throw refusal;
};

it("sh44_an_empty_copy_shows_its_cause", async () => {
  await mountGuest({ "share.open": () => knockOf({ state: "accepted" }), "share.copy": unpushed });
  const region = within(await screen.findByRole("region", { name: "Audit" }));

  expect(region.getByRole("paragraph").textContent).toBe(refusal.message);
  expect(region.queryAllByRole("listitem")).toHaveLength(0);
});

it("sh44_a_later_copy_replaces_the_cause_with_rows", async () => {
  let pushed = false;

  await mountGuest({
    "share.open": () => knockOf({ state: "accepted" }),
    "share.copy": () => {
      if (pushed) return shareCopy;

      pushed = true;

      return unpushed();
    },
  });
  await screen.findByText(refusal.message);
  const rows = within(await screen.findByRole("region", { name: shareCopy.snapshot.name }));
  const button = await rows.findByRole("button", {}, { timeout: 4000 });

  expect(button.getAttribute("aria-label")).toBe(copy.openTerminal("alpha"));
  expect(screen.queryByText(refusal.message)).toBeNull();
});
