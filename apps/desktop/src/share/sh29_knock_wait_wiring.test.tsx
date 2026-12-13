import { screen, fireEvent, waitFor, within } from "@solidjs/testing-library";
import { expect, it } from "vitest";
import type { OpenKnock } from "@contracts/share/OpenKnock";
import { mountGuest, knockOf } from "./guestFixture";
import { copy } from "./copy";

const denied = "saadshahd denied it";

const stopped = "You cancelled";

it("sh29_the_app_shows_the_knock_wait", async () => {
  const { calls } = await mountGuest({ "share.open": () => knockOf({ state: "waiting", key: "SHA256:3fQ", words: ["maple", "orbit", "canvas", "thunder"] }) });
  expect(await screen.findByText(copy.waitingFor("saadshahd"))).toBeTruthy();
  expect(screen.getByRole("region", { name: copy.knockTitle("Audit") })).toBeTruthy();
  expect(calls("share.withdraw")).toBe(0);
});

it("sh29_a_denied_knock_shows_its_cause_and_sends_no_call", async () => {
  const { calls } = await mountGuest({ "share.open": () => knockOf({ state: "denied", cause: denied }) });
  const wait = within(await screen.findByRole("region", { name: copy.knockTitle("Audit") }));
  expect(await wait.findByRole("status")).toBe(wait.getByText(denied));
  expect(within(screen.getByRole("region", { name: copy.knockTitle("Audit") })).queryByRole("button", { name: copy.cancel })).toBeNull();
  expect(calls("share.withdraw")).toBe(0);
});

it("sh29_cancel_withdraws_that_link_once", async () => {
  const cancelled: OpenKnock = knockOf({ state: "cancelled", cause: stopped });
  const { calls, params } = await mountGuest({ "share.open": () => knockOf({ state: "waiting", words: ["a", "b", "c", "d"] }), "share.withdraw": () => cancelled });
  fireEvent.click(within(await screen.findByRole("region", { name: copy.knockTitle("Audit") })).getByRole("button", { name: copy.cancel }));
  const wait = within(await screen.findByRole("region", { name: copy.knockTitle("Audit") }));
  expect(await wait.findByRole("status")).toBe(wait.getByText(stopped));
  await waitFor(() => expect(calls("share.withdraw")).toBe(1));
  expect(params("share.withdraw")).toEqual({ link: "rup://x" });
});
