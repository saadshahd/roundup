import { readFileSync, writeFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { panelOf } from "../src/panel.ts";
import { createPage } from "../src/setup-page.ts";
import { createTypes, type Store } from "../src/types.ts";
import { made, run } from "./audit-history.ts";
import { endMany, page, world } from "./learn-world.ts";
import { fixture, rowsOf, waitFixture } from "./panel.ts";
import { change, findOut } from "./type-fixtures.ts";

const KEPT = new URL("panels.json", import.meta.url);

const agents = { 1: "agent-1", 2: "agent-2", 3: "agent-3" };

const picked = (options: readonly string[], value: string | undefined, over: { off?: boolean; why?: string } = {}) => ({ options, value, why: over.why ?? "It reads like a change.", off: over.off ?? false });

const types = ["Change", "Draft first", "Find out"];

const rowPanels = () => [
	panelOf([]),
	panelOf([
		fixture(1, { turn: "stuck", rung: 3, cause: "Conflict with main in `a.md`", wait: waitFixture(1, { choices: ["Run again", "Stop"] }), agents }),
		fixture(2, { turn: "you", rung: 0, agents: { 0: "agent-1" }, step: "Talk" }),
		fixture(3, { turn: "you", rung: 4, review: true, wait: waitFixture(3, { choices: ["Approve", "Stop"] }), agents, files: [{ path: "a.md", added: 1, removed: 0 }, { path: "b.md", added: 2, removed: 1 }] }),
		fixture(4, { turn: "agent", rung: 1, agents: { 1: "agent-1" }, step: "Plan" }),
		fixture(5, { turn: "agent", rung: 2, skipped: true, agents: { 2: "agent-2" }, step: "Build" }),
		fixture(6, { turn: "hum", rung: 3, agents }),
		fixture(7, { turn: "hum", rung: 5 }),
		fixture(8, { place: "queued", turn: undefined, rung: 0, chip: "next", after: "Starts after #1 or #2" }),
		fixture(9, { place: "waiting", turn: undefined, rung: 0, chip: "waits on #8" }),
		fixture(10, { place: "landed", turn: undefined, rung: 6, agents }),
		fixture(11, { place: "landed", turn: undefined, rung: 6, unlanded: ["a.md"] }),
		fixture(15, { place: "stopped", turn: undefined, rung: -1, chip: "stopped" }),
		fixture(16, { turn: "agent", rung: 3, agents, step: "Fix", fixing: "1/3" }),
	]),
	panelOf([fixture(12, { place: "queued", turn: undefined, rung: 0, chip: "queued" })]),
	panelOf([fixture(13, { turn: "you", rung: 0, wait: waitFixture(13), agents: { 0: "agent-1" } })]),
	panelOf([
		fixture(21, { pick: picked(types, "Change") }),
		fixture(22, { pick: picked(types, "Find out", { off: true }) }),
		fixture(23, { pick: picked(types, undefined, { why: "Which type is it?" }), turn: "you", wait: waitFixture(23, { choices: types }) }),
		fixture(24, { pick: picked([...types, "Copy", "Fix"], "Fix") }),
		fixture(25, { pick: picked(["Change"], "Change") }),
		fixture(26, { skipAsk: { step: "Review", warning: "It will merge without a review." } }),
		fixture(27, { skipAsk: { step: "Review" }, pick: picked(types, "Change") }),
	]),
	panelOf([fixture(14, { turn: "agent", rung: 2, wait: waitFixture(14, { text: "Run cap reached", choices: ["Continue", "Stop"], steps: ["building", "checking"], at: 1, step: "checking", cap: { runs: 8 } }), agents, step: "Check" })]),
];

const listPanel = (): Panel => ({ root: "root", elements: { root: { kind: "stack", children: [] } } });

const pageStates = async (): Promise<Panel[]> => {
	const kept = new Map<string, object>();
	const store: Store = { get: async ({ key }) => kept.get(key) ?? null, set: async ({ key, value }) => kept.set(key, value) && {} };
	const known = createTypes(store);
	const shown: Panel[] = [];
	let had = false;

	const ui = createPage({
		allowed: true,
		sorter: async () => undefined,
		read: async () => run(made([{ n: 60, kind: "change" }, { n: 25, kind: "draft" }, { n: 15, kind: "find" }])),
		keep: async () => undefined,
		kept: async () => undefined,
		save: async (type, examples) => void (await known.save(type, examples)),
		types: () => known.all(),
		offers: async () => [{ id: "claude", label: "Claude Code", models: [{ id: "opus", label: "Opus" }] }],
		inFlight: async () => ["#7"],
		own: async () => [],
		undo: (name) => known.undo(name),
		hadTodo: async () => had,
		runsOn: async () => undefined,
		show: async (panel) => void shown.push(panel),
	});

	const click = async (action: string, args: { type?: string; value?: string; step?: string } = {}) => (await ui.click({ action, args }), await ui.idle());

	await ui.over(listPanel());
	await click("hum.read");

	const left = shown.length;

	await click("hum.leave-out", { type: "Change" });
	await click("hum.look", { type: "Draft first", value: "always" });
	await click("hum.accept");

	had = true;
	await known.save(change);
	await known.save(findOut);
	await ui.over(listPanel());
	await click("hum.types-of-work");
	await click("hum.add-step", { value: "Agent" });
	await click("hum.add-step", { value: "You" });
	await click("hum.pick-type", { type: "Find out" });

	return shown.slice(0, left).concat(shown.slice(left));
};

const proposalStates = async (): Promise<Panel[]> => {
	const w = await world();

	await endMany(w, 5);

	const p = await page(w);

	await p.over();
	await p.click("hum.open-proposal");

	const open = p.last();

	await p.click("hum.add-proposal");

	return [open, p.last()];
};

const drawn = async (): Promise<Panel[]> => [...rowPanels(), ...(await pageStates()), ...(await proposalStates())];

describe("HU93", () => {
	it("hu93_a_row_chip_is_a_chip_element", () => {
		const panel = panelOf([fixture(249, { place: "queued", turn: undefined, rung: 0, chip: "queued" })]);
		const element = panel.elements["wait-249"];

		expect(element?.kind === "wait-row" && element.chip != null ? panel.elements[element.chip]?.kind : undefined).toBe("chip");
		expect(rowsOf(panel)).toEqual([{ title: "#249 Todo 249", chip: "queued" }]);
	});

	it("hu93_the_kept_panels_are_what_hum_builds", async () => {
		const now = await drawn();

		if (process.env.UPDATE_PANELS === "1") writeFileSync(KEPT, `${JSON.stringify(now, null, 2)}\n`);

		expect(JSON.parse(readFileSync(KEPT, "utf8"))).toEqual(now);
	});
});
