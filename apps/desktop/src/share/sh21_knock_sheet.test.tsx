import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { itemOf, railCallsTo } from "../rail/railFixture";
import { knock, mountKnocking } from "./knockFixture";

afterEach(cleanup);

it("sh21_accept_sends_share_accept_once", async () => {
  const { app } = await mountKnocking(() => [knock()]);

  fireEvent.click(itemOf("Audit"));

  const sheet = await screen.findByRole("dialog");

  expect(within(sheet).getByText('@alex wants to join "Audit".')).toBeTruthy();
  expect(within(sheet).getByRole("link", { name: "github.com/alex" }).getAttribute("href")).toBe("https://github.com/alex");
  expect(within(sheet).getByText(/SHA256:3fQx9/)).toBeTruthy();
  expect(within(sheet).getAllByRole("listitem").map(item => item.textContent)).toEqual(["maple", "orbit", "canvas", "thunder"]);

  const accept = within(sheet).getByRole("button", { name: "Accept" });

  fireEvent.click(accept);
  fireEvent.click(accept);
  await waitFor(() => expect(railCallsTo(app, "share.accept")).toEqual([{ knock: "k1" }]));
  expect(railCallsTo(app, "share.deny")).toEqual([]);
});

it("sh21_deny_sends_share_deny", async () => {
  const { app } = await mountKnocking(() => [knock()]);

  fireEvent.click(itemOf("Audit"));
  fireEvent.click(await screen.findByRole("button", { name: "Deny" }));
  await waitFor(() => expect(railCallsTo(app, "share.deny")).toEqual([{ knock: "k1" }]));
  expect(railCallsTo(app, "share.accept")).toEqual([]);
});

it("sh21_a_knock_not_waiting_opens_no_sheet", async () => {
  for (const state of ["proving", "accepted", "denied"] as const) {
    const { app } = await mountKnocking(() => [knock({ state, ...(state === "proving" ? { login: null, words: null, fingerprint: null } : {}) })]);

    fireEvent.click(itemOf("Audit"));
    await waitFor(() => expect(railCallsTo(app, "share.knocks")).toHaveLength(1));
    await Promise.resolve();
    expect(screen.queryByRole("dialog")).toBeNull();
    cleanup();
  }
});

it("sh21_no_other_surface_can_accept", async () => {
  const { app } = await mountKnocking(() => [knock()]);

  expect(screen.queryByRole("button", { name: /accept|deny/i })).toBeNull();
  fireEvent.click(itemOf("Audit"));
  await screen.findByRole("dialog");
  fireEvent.keyDown(document, { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(screen.queryByRole("button", { name: /accept|deny/i })).toBeNull();
  expect(app.calls.filter(call => call.method === "share.accept" || call.method === "share.deny")).toEqual([]);
});
