import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { WorkstreamTokens } from "@contracts/tokens/WorkstreamTokens";
import { chooseAction, mountRail, railCallsTo } from "./railFixture";
import { door } from "../testing/nodes";

afterEach(cleanup);

const read = (over: Partial<WorkstreamTokens> = {}): WorkstreamTokens => ({
  total: 1_200_000,
  at_least: false,
  door: 400_000,
  agents: { count: 7, tokens: 800_000 },
  engines: [
    { engine: "claude-code", label: "Claude Code", tokens: 1_000_000, limits: [{ label: "This week", share: 8 }, { label: "5 hours", share: null }] },
    { engine: "codex", label: "Codex", tokens: 200_000, limits: [{ label: "This week", share: null }] },
  ],
  ...over,
});

const mountTokens = (answer: () => WorkstreamTokens) => mountRail(
  [door("ws1", "idle", "Ready", { name: "Audit" })],
  [], undefined, undefined, {}, [], undefined,
  app => { app.handlers["rail.tokens"] = answer; },
);

it("wtk4_the_view_shows_total_door_agents_and_a_share_per_engine", async () => {
  const { app } = await mountTokens(() => read());

  await chooseAction(app, "Audit", "Tokens");
  const sheet = await screen.findByRole("dialog");

  await within(sheet).findByText("1.2M");
  expect(within(sheet).getByText("Door").nextElementSibling?.textContent).toBe("400k");
  expect(within(sheet).getByText("Agents (7)").nextElementSibling?.textContent).toBe("800k");
  expect(within(sheet).getByText("Claude Code, this week").nextElementSibling?.textContent).toBe("~8%");
  expect(within(sheet).getByText("estimated · cached input not counted")).toBeTruthy();
  expect(railCallsTo(app, "rail.tokens")).toEqual([{ workstream: "ws1" }]);

  fireEvent.click(within(sheet).getByRole("button", { name: "Refresh" }));
  await waitFor(() => expect(railCallsTo(app, "rail.tokens")).toHaveLength(2));
});

it("wtk4_an_entry_without_a_share_shows_no_percent", async () => {
  const { app } = await mountTokens(() => read());

  await chooseAction(app, "Audit", "Tokens");
  const sheet = await screen.findByRole("dialog");
  const line = (await within(sheet).findByText("Codex, this week")).parentElement!;

  expect(line.lastElementChild?.textContent).toBe("200k");
});

it("wtk4_a_failed_read_shows_its_cause_and_no_number", async () => {
  const { app } = await mountTokens(() => { throw new Error("transcripts are unreachable"); });

  await chooseAction(app, "Audit", "Tokens");
  const sheet = await screen.findByRole("dialog");

  await within(sheet).findByText(/transcripts are unreachable/);
  expect(within(sheet).queryAllByRole("definition")).toHaveLength(0);
});
