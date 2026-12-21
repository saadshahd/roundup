import { readFileSync, writeFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { panelOf } from "../src/panel.ts";
import { fixture, rowsOf, waitFixture } from "./panel.ts";

const KEPT = new URL("panels.json", import.meta.url);

const agents = { 1: "agent-1", 2: "agent-2", 3: "agent-3" };

/** Every shape of panel hum builds: the empty one, and a row of each state, with its buttons. */
const drawn = () => [
	panelOf([]),
	panelOf([
		fixture(1, { turn: "stuck", rung: 3, cause: "Conflict with main in `a.md`", wait: waitFixture(1, { choices: ["Run again", "Stop"] }), agents }),
		fixture(2, { turn: "you", rung: 0, agents: { 0: "agent-1" }, step: "Talk" }),
		fixture(3, { turn: "you", rung: 4, review: true, wait: waitFixture(3, { choices: ["Approve", "Stop"] }), agents, files: ["a.md", "b.md"] }),
		fixture(4, { turn: "agent", rung: 1, agents: { 1: "agent-1" }, step: "Plan" }),
		fixture(5, { turn: "agent", rung: 2, skipped: true, agents: { 2: "agent-2" }, step: "Build" }),
		fixture(6, { turn: "hum", rung: 3, agents }),
		fixture(7, { turn: "hum", rung: 5 }),
		fixture(8, { place: "queued", turn: undefined, rung: 0, chip: "next", after: "Starts after #1 or #2" }),
		fixture(9, { place: "waiting", turn: undefined, rung: 0, chip: "waits on #8" }),
		fixture(10, { place: "landed", turn: undefined, rung: 6, agents }),
		fixture(11, { place: "landed", turn: undefined, rung: 6, unlanded: ["a.md"] }),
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

	// The Daemon's own check runs over this file: `hu93_the_daemon_accepts_every_panel_hum_builds` in the Daemon crate. Run with UPDATE_PANELS=1 to write it.
	it("hu93_the_kept_panels_are_what_hum_builds", () => {
		if (process.env.UPDATE_PANELS === "1") writeFileSync(KEPT, `${JSON.stringify(drawn(), null, 2)}\n`);

		expect(JSON.parse(readFileSync(KEPT, "utf8"))).toEqual(drawn());
	});
});
