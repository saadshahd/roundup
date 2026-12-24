import { readFileSync, writeFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { panelOf } from "../src/panel.ts";
import { fixture, rowsOf, waitFixture } from "./panel.ts";

const KEPT = new URL("panels.json", import.meta.url);

const agents = { 1: "agent-1", 2: "agent-2", 3: "agent-3" };

const drawn = () => [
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
	panelOf([fixture(14, { turn: "agent", rung: 2, wait: waitFixture(14, { text: "Run cap reached", choices: ["Continue", "Stop"], steps: ["building", "checking"], at: 1, step: "checking", cap: { runs: 8 } }), agents, step: "Check" })]),
];

describe("HU93", () => {
	it("hu93_a_row_chip_is_a_chip_element", () => {
		const panel = panelOf([fixture(249, { place: "queued", turn: undefined, rung: 0, chip: "queued" })]);
		const element = panel.elements["wait-249"];

		expect(element?.kind === "wait-row" && element.chip != null ? panel.elements[element.chip]?.kind : undefined).toBe("chip");
		expect(rowsOf(panel)).toEqual([{ title: "#249 Todo 249", chip: "queued" }]);
	});

	it("hu93_the_kept_panels_are_what_hum_builds", () => {
		if (process.env.UPDATE_PANELS === "1") writeFileSync(KEPT, `${JSON.stringify(drawn(), null, 2)}\n`);

		expect(JSON.parse(readFileSync(KEPT, "utf8"))).toEqual(drawn());
	});
});
