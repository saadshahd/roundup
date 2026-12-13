import { cleanup, fireEvent, screen } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { OpenKnock } from "@contracts/share/OpenKnock";
import type { ShareCopy } from "@contracts/share/ShareCopy";
import { mountRail, pinnedAdd, railCallsTo } from "../rail/railFixture";
import { agent } from "../testing/nodes";
import { copy } from "./copy";

const LINK = "sam.tail:1/abc123";

const knock = (patch: Partial<OpenKnock>): OpenKnock => ({ link: LINK, key: "SHA256:3fQ", words: null, state: "proving", cause: null, ...patch });

afterEach(cleanup);

const wait = (ms: number) => new Promise(resolve => setTimeout(resolve, ms));

const follow = async (answers: [OpenKnock, ...OpenKnock[]], setup: (app: Awaited<ReturnType<typeof mountRail>>["app"]) => void = () => {}) => {
  const m = await mountRail([agent("a", "idle", "")]);
  let at = 0;

  m.app.handlers["share.open"] = () => answers[Math.min(at++, answers.length - 1)] ?? answers[0];
  setup(m.app);
  fireEvent.click(pinnedAdd());
  fireEvent.click(await screen.findByRole("menuitem", { name: copy.openLinkMenu }));
  const input = await screen.findByRole("textbox", { name: copy.linkLabel });

  await wait(0);
  fireEvent.input(input, { target: { value: LINK } });
  await wait(0);
  fireEvent.click(screen.getByRole("button", { name: copy.openLink }));
  await screen.findByRole("region", { name: copy.knockTitle(copy.aSharedWorkstream) });

  return m;
};

it("sh35_the_screen_follows_the_knock_to_failed", async () => {
  const { app } = await follow([knock({}), knock({ state: "failed", cause: "gh did not answer" })]);

  expect(screen.getByRole("button", { name: copy.cancel })).toBeTruthy();
  await screen.findByText("gh did not answer", {}, { timeout: 4000 });
  expect(screen.queryByRole("button", { name: copy.cancel })).toBeNull();
  expect(railCallsTo(app, "share.open")).toHaveLength(2);
});

it("sh35_an_accepted_knock_loads_the_copy_and_stops_polling", async () => {
  const shared: ShareCopy = { snapshot: { workstream: "w1", name: "Kitchen", owner: "sam", agents: [{ name: "cook", status: "idle", login: "sam", mac: "Sam's Mac" }] }, at: Date.now(), up: true };
  const { app } = await follow([knock({ state: "waiting", words: ["a", "b", "c", "d"] }), knock({ state: "accepted" })], app => { app.handlers["share.copy"] = () => shared; });

  await screen.findByRole("region", { name: "Kitchen" }, { timeout: 4000 });
  expect(railCallsTo(app, "share.copy")).toEqual([{ link: LINK }]);
  await wait(2300);
  expect(railCallsTo(app, "share.open")).toHaveLength(2);
});
