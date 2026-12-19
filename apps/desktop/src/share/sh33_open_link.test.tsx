import { cleanup, fireEvent, screen } from "@solidjs/testing-library";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it } from "vitest";
import type { OpenKnock } from "@contracts/share/OpenKnock";
import { mountRail, pinnedAdd, railCallsTo } from "../rail/railFixture";
import { agent } from "../testing/nodes";
import { copy } from "./copy";

afterEach(cleanup);

const LINK = "sam.tail:1/abc123";

const proving: OpenKnock = { link: LINK, key: "SHA256:3fQ", words: null, state: "proving", cause: null };

const openDialog = async (setup: (app: Awaited<ReturnType<typeof mountRail>>["app"]) => void) => {
  const m = await mountRail([agent("a", "idle", "")]);

  setup(m.app);
  fireEvent.click(pinnedAdd());
  fireEvent.click(await screen.findByRole("menuitem", { name: copy.openLinkMenu }));

  return { ...m, input: await screen.findByRole("textbox", { name: copy.linkLabel }) };
};

const submit = async (input: HTMLElement, value: string) => {
  fireEvent.input(input, { target: { value } });
  await new Promise(resolve => setTimeout(resolve, 0));
  fireEvent.click(screen.getByRole("button", { name: copy.openLink }));
};

it("sh33_the_pasted_link_calls_share_open_once", async () => {
  const { app, input } = await openDialog(app => { app.handlers["share.open"] = () => proving; });

  await submit(input, ` ${LINK} `);
  fireEvent.click(screen.getByRole("button", { name: copy.openLink }));
  await screen.findByRole("region", { name: copy.knockTitle(copy.aSharedWorkstream) });
  expect(railCallsTo(app, "share.open")).toEqual([{ link: LINK }]);
  expect(screen.getByText(copy.signedWith("SHA256:3fQ"))).toBeTruthy();
});

it("sh33_a_bad_link_sends_no_call", async () => {
  const { app, input } = await openDialog(app => { app.handlers["share.open"] = () => proving; });

  await submit(input, "");
  await screen.findByText(copy.noShareLink);
  await submit(input, "not a link");
  await screen.findByText(copy.notShareLink);
  expect(screen.getByRole("dialog")).toBeTruthy();
  expect(railCallsTo(app, "share.open")).toEqual([]);
});

it("sh33_a_refused_open_shows_its_cause", async () => {
  const { input } = await openDialog(app => { app.handlers["share.open"] = () => { throw new Error("the Daemon refuses this link"); }; });

  await submit(input, LINK);
  await screen.findByText("the Daemon refuses this link");
  expect(screen.getByRole("textbox", { name: copy.linkLabel })).toBeTruthy();
  expect(screen.queryByRole("region", { name: copy.knockTitle(copy.aSharedWorkstream) })).toBeNull();
});

it("sh33_typing_into_the_field_sends_that_text_to_share_open", async () => {
  const { app, input } = await openDialog(app => { app.handlers["share.open"] = () => proving; });

  await userEvent.type(input, LINK);
  expect(input).toHaveProperty("value", LINK);
  await userEvent.click(screen.getByRole("button", { name: copy.openLink }));
  await screen.findByRole("region", { name: copy.knockTitle(copy.aSharedWorkstream) });
  expect(railCallsTo(app, "share.open")).toEqual([{ link: LINK }]);
});
