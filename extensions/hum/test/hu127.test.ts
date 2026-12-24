import { describe, expect, it } from "vitest";
import { panelOf, type Row } from "../src/panel.ts";
import { buttonsOf, childrenOf, fixture, waitFixture } from "./panel.ts";

const agents = { 0: "agent-0", 1: "agent-1", 2: "agent-2", 3: "agent-3", 4: "agent-4" };

const read = (row: Row) => {
	const panel = panelOf([row]);
	const id = `wait-${row.todo}`;
	const wait = panel.elements[id];
	const track = panel.elements[`${id}-track`];

	return {
		tone: wait?.kind === "wait-row" ? wait.tone : undefined,
		track: track?.kind === "step-track" ? { at: track.at, label: track.label, tone: track.tone, passed: track.passed, skipped: track.skipped } : undefined,
		buttons: buttonsOf(panel, id).map((button) => [button.label, button.icon ?? null, button.primary] as const),
		sentence: (suffix: string) => {
			const element = panel.elements[`${id}-${suffix}`];

			return element?.kind === "sentence" ? element.parts.map((part) => part.text).join("") : element?.kind === "text" ? element.text : undefined;
		},
	};
};

const ladder = (row: Row) => panelOf([row]).elements[`wait-${row.todo}-track`];

describe("HU127", () => {
	it("hu127_empty_copy", () => {
		const panel = panelOf([]);
		const texts = Object.values(panel.elements).flatMap((element) => (element.kind === "heading" || element.kind === "text" ? [element.text] : []));

		expect(texts).toEqual(["No Todos for hum yet", "hum builds what you give it."]);
	});

	it("hu127_the_add_field", () => {
		const panel = panelOf([]);

		expect(panel.elements.add).toEqual({ kind: "input", label: "Give hum a Todo", name: "title" });
		expect(panel.elements["add-go"]).toMatchObject({ kind: "button", action: { name: "hum.add" } });
		expect(childrenOf(panel).slice(0, 2)).toEqual(["add", "add-go"]);
	});

	it("hu127_queued_detail", () => {
		const row = read(fixture(2, { place: "queued", turn: undefined, rung: 0, chip: "next", after: "Starts after #1 or #2" }));

		expect(row.sentence("after")).toBe("Starts after #1 or #2");
		expect(row.buttons).toEqual([["Take it out of hum's line", "circle-stop", false], ["Start next", null, true]]);
	});

	it("hu127_talk_your_turn", () => {
		const row = read(fixture(1, { turn: "you", rung: 0, agents: { 0: "agent-0" }, step: "Talk" }));

		expect(row.tone).toBe("waiting");
		expect(row.track).toMatchObject({ at: 0, label: "you", tone: "amber", passed: [] });
		expect(row.buttons[0]).toEqual(["Answer the Agent", "square-terminal", true]);
	});

	it("hu127_talk_agents_turn", () => {
		const row = read(fixture(1, { turn: "agent", rung: 0, agents: { 0: "agent-0" }, step: "Talk" }));

		expect(row.track).toMatchObject({ at: 0, label: "Agent", tone: "accent" });
		expect(row.buttons.map(([label]) => label)).toEqual(["Talk Agent", "Stop"]);
	});

	it("hu127_planning", () => {
		const row = read(fixture(1, { turn: "agent", rung: 1, agents, step: "Plan" }));

		expect(row.track).toMatchObject({ at: 1, passed: [0], label: "Agent", tone: "accent" });
		expect(row.buttons.map(([label]) => label)).toEqual(["Plan Agent", "Stop"]);
	});

	it("hu127_building", () => {
		const row = read(fixture(1, { turn: "agent", rung: 2, agents, step: "Build" }));

		expect(row.track).toMatchObject({ at: 2, passed: [0, 1], label: "Agent" });
		expect(row.buttons.map(([label]) => label)).toEqual(["Build Agent", "Stop"]);
	});

	it("hu127_hum_checks", () => {
		const row = read(fixture(1, { turn: "hum", rung: 3, agents }));

		expect(row.track).toMatchObject({ at: 3, passed: [0, 1, 2], label: "hum", tone: "text" });
		expect(row.buttons).toEqual([["Check output", "scroll-text", false], ["Stop", "circle-stop", false]]);
	});

	it("hu127_fixing", () => {
		const row = read(fixture(1, { turn: "agent", rung: 2, agents, step: "Fix" }));

		expect(row.track).toMatchObject({ at: 2, label: "Agent", tone: "accent" });
		expect(row.buttons.map(([label]) => label)).toEqual(["Fix Agent", "Stop"]);
	});

	it("hu127_your_review", () => {
		const row = read(fixture(1, { turn: "you", rung: 4, review: true, wait: waitFixture(1, { choices: ["Approve", "Stop"] }), agents, files: [{ path: "a.md", added: 1, removed: 0 }, { path: "b.md", added: 2, removed: 1 }] }));

		expect(row.track).toMatchObject({ at: 4, passed: [0, 1, 2, 3], label: "you", tone: "amber" });
		expect(row.sentence("file-0")).toBe("+1 \u22120 a.md");
		expect(row.sentence("file-1")).toBe("+2 \u22121 b.md");
		expect(row.buttons).toEqual([["Diff", "diff", false], ["Ask for changes", "message-circle", false], ["Approve and land", null, true]]);
	});

	it("hu127_landing", () => {
		const row = read(fixture(1, { turn: "hum", rung: 5, agents }));

		expect(row.track).toMatchObject({ at: 5, passed: [0, 1, 2, 3, 4], label: "hum", tone: "text" });
	});

	it("hu127_landed", () => {
		const row = read(fixture(1, { place: "landed", turn: undefined, rung: 6, agents }));

		expect(row.tone).toBe("pass");
		expect(row.track).toMatchObject({ at: 5, passed: [0, 1, 2, 3, 4], label: "", tone: "green" });
		expect(row.buttons).toEqual([["Clear", "x", false]]);
	});

	it("hu127_stuck", () => {
		const row = read(fixture(1, { turn: "stuck", rung: 3, cause: "Conflict with main in `a.md`", wait: waitFixture(1, { choices: ["Restart", "Stop"] }), agents }));

		expect(row.tone).toBe("fault");
		expect(row.track).toMatchObject({ at: 3, label: "stuck", tone: "red" });
		expect(row.sentence("cause")).toBe("Conflict with main in a.md");
		expect(row.buttons.map(([label]) => label)).toEqual(["Check Agent", "Rebuild on main", "Stop"]);
	});

	it("hu127_a_skipped_step_is_an_outline", () => {
		const track = ladder(fixture(1, { turn: "agent", rung: 2, skipped: true, agents }));

		expect(track).toMatchObject({ skipped: [0], passed: [1] });
	});

	it("hu127_row_order", () => {
		const order = [
			fixture(1, { place: "landed", turn: undefined, rung: 6 }),
			fixture(2, { place: "queued", turn: undefined, rung: 0, chip: "next" }),
			fixture(3, { turn: "hum", rung: 3 }),
			fixture(4, { turn: "agent", rung: 2 }),
			fixture(5, { turn: "you", rung: 0 }),
			fixture(6, { turn: "stuck", rung: 3, cause: "x" }),
		];

		expect(childrenOf(panelOf(order)).filter((id) => id.startsWith("wait-")).map((id) => Number(id.slice(5)))).toEqual([6, 5, 4, 3, 2, 1]);
	});

	it("hu127_no_noise_text", () => {
		const panel = panelOf([fixture(1, { turn: "you", rung: 0 }), fixture(2, { turn: "agent", rung: 2 })]);
		const texts = Object.values(panel.elements).flatMap((element) => (element.kind === "heading" || element.kind === "text" ? [element.text] : []));

		expect(texts.join(" ")).not.toMatch(/Click the panel|use keys|hum ·|landed of/);
		expect(Object.values(panel.elements).some((element) => element.kind === "statechart" || element.kind === "fact-row")).toBe(false);
	});
});
