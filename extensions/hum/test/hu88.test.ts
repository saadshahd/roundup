import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { createRuns, type Host } from "../src/run.ts";
import { Kind } from "../src/schema.ts";
import { rowsOf } from "./panel.ts";
import { report } from "./report.ts";

const docs = JSON.parse(readFileSync(new URL("../defaults/kinds/docs.json", import.meta.url), "utf8"));

const kindOf = (next: string) => {
	const kind = structuredClone(docs);

	kind.machine.states.building.invoke.onDone = { target: next };
	kind.machine.states.limbo = {};
	kind.machine.states.fixing.invoke.onDone = { target: "fixing" };

	return Kind.parse(kind);
};

type Setup = { next?: string; todosAtOnce?: number; refused?: string; blockers?: Record<number, number[]> };

const setup = ({ next = "done", todosAtOnce = 5, refused, blockers = {} }: Setup = {}) => {
	const panels: Panel[] = [];
	let n = 0;

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body: "Kind: docs", refs: [], blocked: blockers[id] !== undefined, blockers: blockers[id] ?? [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce, runCap: 99 }),
		spawn: async () => ({ id: `agent-${++n}` }),
		ask: async () => undefined,
		send: async () => undefined,
		show: async (panel) => void panels.push(panel),
		complete: async () => undefined,
		handToUser: async () => undefined,
		openPr: async () => ({ number: 1 }),
		armAutoMerge: async () => undefined,
		has: async () => true,
		base: async () => "main",
		land: async () => (refused === undefined ? { merged: true } : { refused }),
	};

	return { panels, runs: createRuns(host, { kinds: { docs: kindOf(next) }, roles: {} }) };
};

const textsOf = (panel: Panel | undefined) => Object.values(panel?.elements ?? {}).flatMap((element) => (element.kind === "heading" || element.kind === "text" ? [element.text] : []));

describe("HU88", () => {
	it("hu88_one_row_per_owned_todo", async () => {
		const { panels, runs } = setup({ todosAtOnce: 1 });

		await runs.owned(1);
		await runs.owned(2);
		await runs.owned(3);

		expect(rowsOf(panels.at(-1)).map((row) => row.title)).toEqual(["#1 Todo 1", "#2 Todo 2", "#3 Todo 3"]);
	});

	it("hu88_a_row_names_its_state", async () => {
		const { panels, runs } = setup({ todosAtOnce: 1, blockers: { 3: [2] } });

		await runs.owned(1);
		await runs.owned(2);
		await runs.owned(3);

		expect(rowsOf(panels.at(-1))).toEqual([
			{ title: "#1 Todo 1", chip: "Agent" },
			{ title: "#2 Todo 2", chip: "next" },
			{ title: "#3 Todo 3", chip: "waits on #2" },
		]);

		await report(runs, "agent-1");

		expect(rowsOf(panels.at(-1)).find((row) => row.title === "#1 Todo 1")?.chip).toBe("");
	});

	it("hu88_the_row_chip_names_the_state_in_a_word", async () => {
		const { panels, runs } = setup();

		await runs.owned(1);

		expect(rowsOf(panels.at(-1))[0]?.chip).toBe("Agent");
	});

	it("hu88_rows_run_stuck_running_queued_waiting_landed", async () => {
		const { panels, runs } = setup({ todosAtOnce: 2, blockers: { 5: [4] } });

		await runs.owned(1);
		await report(runs, "agent-1");
		await runs.owned(2);
		await runs.owned(3);
		await runs.owned(4);
		await runs.owned(5);
		await runs.ended("agent-2", "error");

		expect(rowsOf(panels.at(-1)).map((row) => row.title.slice(0, 2))).toEqual(["#2", "#3", "#4", "#5", "#1"]);
	});

	it("hu88_the_panel_shows_no_time_token_and_one_add_field", async () => {
		const { panels, runs } = setup();

		await runs.owned(1);

		const elements = Object.values(panels.at(-1)?.elements ?? {});

		expect(elements.filter((element) => element.kind === "input")).toHaveLength(1);
		expect(elements.some((element) => element.kind === "chip" && /\d+\s?(s|m|h)\b/.test(element.text))).toBe(false);
	});
});

describe("HU89", () => {
	it("hu89_an_ended_step_with_no_next_step_is_stuck", async () => {
		const { panels, runs } = setup({ next: "limbo" });

		await runs.owned(1);
		await report(runs, "agent-1");

		expect(rowsOf(panels.at(-1))).toEqual([{ title: "#1 Todo 1", chip: "building ended, no step started" }]);
	});

	it("hu89_a_check_failed_past_the_cap_is_stuck", async () => {
		const { panels, runs } = setup({ next: "fixing" });

		await runs.owned(1);
		await report(runs, "agent-1");

		for (let at = 2; at <= 4; at += 1) await report(runs, `agent-${at}`);

		expect(rowsOf(panels.at(-1))[0]?.chip).toBe("check failed after 3 tries");
	});

	it("hu89_a_refused_landing_is_stuck", async () => {
		const { panels, runs } = setup({ next: "merging", refused: "check_failed_x: The base moved. Rebase it first." });

		await runs.owned(1);
		await report(runs, "agent-1");

		expect(rowsOf(panels.at(-1))[0]?.chip).toBe("landing refused: The base moved");
	});

	it("hu89_no_stuck_reason_is_silent_or_long", async () => {
		const { panels, runs } = setup({ next: "merging", refused: "some_code: one two three four five six seven eight nine ten eleven twelve thirteen fourteen." });

		await runs.owned(1);
		await report(runs, "agent-1");

		const reason = (rowsOf(panels.at(-1))[0]?.chip ?? "");

		expect(reason.split(/\s+/).length).toBeLessThanOrEqual(15);
		expect(reason.length).toBeGreaterThan(0);
	});

	it("hu89_a_run_that_moves_on_leaves_stuck", async () => {
		const { panels, runs } = setup({ next: "limbo" });

		await runs.owned(1);
		await report(runs, "agent-1");
		await runs.answered(1, {});
		await runs.dropped(1);
		await runs.owned(1);

		expect(rowsOf(panels.at(-1))[0]?.chip).toBe("Agent");
	});
});

describe("HU90", () => {
	it("hu90_no_todo_shows_one_line", async () => {
		const { panels, runs } = setup();

		await runs.restore();

		expect(textsOf(panels.at(-1))).toEqual(["Nothing needs you", "Give Hum something to do", "Hum picks the type of work and shows its path here."]);
	});

	it("hu90_prose_is_short_and_nothing_leaves_the_panel", async () => {
		const { panels, runs } = setup({ next: "merging", refused: "some_code: The base moved." });

		await runs.owned(1);
		await report(runs, "agent-1");

		const panel = panels.at(-1);
		const kinds = new Set(Object.values(panel?.elements ?? {}).map((element) => element.kind));

		for (const text of textsOf(panel)) expect(text.split(/\s+/).length).toBeLessThanOrEqual(25);

		expect([...kinds].filter((kind) => /toast|alert|badge|count/i.test(kind))).toEqual([]);
	});
});
