import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { chooseAction, mountRail, railCallsTo } from "../rail/railFixture";
import { door } from "../testing/nodes";
import type { ShareLink } from "@contracts/share/ShareLink";
import { knock } from "./knockFixture";

afterEach(cleanup);

const EXPIRES = Date.UTC(2027, 0, 5, 12, 0);

const mountSharing = (ws: string, start: () => ShareLink = () => ({ workstream: ws, address: "tailcat://a/b", expires_at: EXPIRES, revoked: false })) => mountRail(
  [door(ws, "idle", "Ready", { name: "Audit" })],
  [], undefined, undefined, {}, [], undefined,
  app => {
    app.handlers["share.start"] = start;
    app.handlers["share.knocks"] = () => ({ knocks: [knock({ state: "accepted" })] });
    app.handlers["share.revoke"] = () => null;
    app.handlers["share.remove"] = () => null;
  },
);

it("sh38_share_starts_a_share_and_shows_the_link", async () => {
  const { app } = await mountSharing("ws1");

  await chooseAction(app, "Audit", "With someone…");
  const sheet = await screen.findByRole("dialog");

  expect(await within(sheet).findByRole("textbox", { name: "Share link" })).toHaveProperty("value", "tailcat://a/b");
  expect(within(sheet).getByText(/Takes knocks until .*2027/)).toBeTruthy();
  expect(within(within(sheet).getByRole("list", { name: "People" })).getAllByRole("listitem")).toHaveLength(1);
  expect(railCallsTo(app, "share.start")).toEqual([{ workstream: "ws1" }]);
});

it("sh38_an_already_shared_workstream_opens_the_sheet", async () => {
  const { app } = await mountSharing("ws2");

  await chooseAction(app, "Audit", "With someone…");
  fireEvent.click(await screen.findByRole("button", { name: "Done" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  await chooseAction(app, "Audit", "With someone…");
  await screen.findByRole("dialog");
  expect(railCallsTo(app, "share.start")).toHaveLength(2);
});

it("sh38_revoke_link_sends_share_revoke_once", async () => {
  const { app } = await mountSharing("ws3");

  await chooseAction(app, "Audit", "With someone…");
  const revoke = await screen.findByRole("button", { name: "Revoke link" });

  fireEvent.click(revoke);
  fireEvent.click(revoke);
  await waitFor(() => expect(within(screen.getByRole("dialog")).getAllByRole("button")).toHaveLength(1));
  expect(railCallsTo(app, "share.revoke")).toEqual([{ workstream: "ws3" }]);
});

it("sh38_remove_sends_share_remove_for_that_guest", async () => {
  const { app } = await mountSharing("ws4");

  await chooseAction(app, "Audit", "With someone…");
  fireEvent.click(await screen.findByRole("button", { name: "Remove @alex" }));
  await waitFor(() => expect(railCallsTo(app, "share.remove")).toEqual([{ workstream: "ws4", login: "alex" }]));
});

it("sh38_a_failed_start_shows_its_cause", async () => {
  const { app } = await mountSharing("ws5", () => { throw new Error("tailcat failed: tailcat printed no address"); });

  await chooseAction(app, "Audit", "With someone…");
  const sheet = await screen.findByRole("dialog");

  expect(await within(sheet).findByText(/tailcat printed no address/)).toBeTruthy();
  expect(within(sheet).queryAllByRole("textbox")).toHaveLength(0);
});

it("sh39_a_second_share_calls_start_again_and_shows_the_new_link", async () => {
  let n = 0;
  const { app } = await mountSharing("ws6", () => ({ workstream: "ws6", address: `tailcat://a/${++n}`, expires_at: EXPIRES, revoked: false }));

  await chooseAction(app, "Audit", "With someone…");
  fireEvent.click(await screen.findByRole("button", { name: "Done" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  await chooseAction(app, "Audit", "With someone…");

  await waitFor(() => expect(screen.getByRole("textbox", { name: "Share link" })).toHaveProperty("value", "tailcat://a/2"));
  expect(railCallsTo(app, "share.start")).toHaveLength(2);
});

it("sh39_a_failed_second_start_shows_its_cause_and_no_link", async () => {
  let n = 0;

  const { app } = await mountSharing("ws7", () => {
    if (++n > 1) throw new Error("tailcat failed: gone");

    return { workstream: "ws7", address: "tailcat://a/1", expires_at: EXPIRES, revoked: false };
  });

  await chooseAction(app, "Audit", "With someone…");
  fireEvent.click(await screen.findByRole("button", { name: "Done" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  await chooseAction(app, "Audit", "With someone…");

  const sheet = await screen.findByRole("dialog");
  expect(await within(sheet).findByText(/gone/)).toBeTruthy();
  expect(within(sheet).queryAllByRole("textbox")).toHaveLength(0);
});
