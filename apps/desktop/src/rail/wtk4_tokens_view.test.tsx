import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { WorkstreamTokens } from "@contracts/tokens/WorkstreamTokens";
import { chooseAction, mountRail, railCallsTo } from "./railFixture";
import { door } from "../testing/nodes";
import { copy } from "./copy";
import { countOf } from "./TokensSheet";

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

const tokens = read();

const mountTokens = (answer: () => WorkstreamTokens) => mountRail(
  [door("ws1", "idle", "Ready", { name: "Audit" })],
  [], undefined, undefined, {}, [], undefined,
  app => { app.handlers["rail.tokens"] = answer; },
);

const open = async () => {
  const mounted = await mountTokens(() => tokens);

  await chooseAction(mounted.app, "Audit", "Tokens");
  const sheet = await screen.findByRole("dialog");

  await waitFor(() => expect(within(sheet).queryAllByRole("definition").length).toBeGreaterThan(0));

  return { app: mounted.app, sheet };
};

const lines = (sheet: HTMLElement) => within(sheet).getAllByRole("listitem").map(line => line.textContent);

it("wtk4_the_view_shows_total_door_agents_and_a_share_per_engine", async () => {
  const { app, sheet } = await open();

  expect(within(sheet).getAllByRole("term").map(name => name.textContent)).toEqual([copy.tokensMenu, copy.tokensDoor, copy.tokensAgents(tokens.agents.count)]);
  expect(within(sheet).getAllByRole("definition").map(value => value.textContent)).toEqual([countOf(tokens.total), countOf(tokens.door ?? 0), countOf(tokens.agents.tokens ?? 0)]);
  expect(lines(sheet)[0]).toBe(copy.tokensLimitName("Claude Code", "This week") + copy.tokensShare(8));
  expect(sheet.textContent).toContain(copy.tokensNote);
  expect(railCallsTo(app, "rail.tokens")).toEqual([{ workstream: "ws1" }]);

  fireEvent.click(within(sheet).getByRole("button", { name: copy.tokensRefresh }));
  await waitFor(() => expect(railCallsTo(app, "rail.tokens")).toHaveLength(2));
});

it("wtk4_an_entry_without_a_share_shows_no_percent", async () => {
  const { sheet } = await open();

  expect(lines(sheet)).toContain(copy.tokensLimitName("Codex", "This week") + countOf(200_000));
  expect(lines(sheet).filter(line => line?.includes("~"))).toHaveLength(1);
});

it("wtk4_a_failed_read_shows_its_cause_and_no_number", async () => {
  const { app } = await mountTokens(() => { throw new Error("transcripts are unreachable"); });

  await chooseAction(app, "Audit", "Tokens");
  const sheet = await screen.findByRole("dialog");

  await within(sheet).findByText(/transcripts are unreachable/);
  expect(within(sheet).queryAllByRole("definition")).toHaveLength(0);
});
