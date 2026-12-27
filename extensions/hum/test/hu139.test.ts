import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { createRuns, type Host, type StepSpawn } from "../src/run.ts";
import type { Saved } from "../src/saved.ts";
import { Kind } from "../src/schema.ts";
import { rowsOf } from "./panel.ts";
import { report } from "./report.ts";

const read = (file: string) => readFileSync(new URL(`../${file}`, import.meta.url), "utf8");

const kinds = Object.fromEntries(["docs", "feature", "fix"].map((name) => [name, Kind.parse(JSON.parse(read(`defaults/kinds/${name}.json`)))]));

const CLEAR = "Kind: feature\n\n## Outcome\nA hum row says why it waits.\n\n## Done when\nThe row's chip names the cause.";

const FINISHED = ["It finished", "Run again", "Stop"];

const world = (body = "Kind: docs", ended?: string, kept = new Map<number, Saved | undefined>()) => {
	const spawns: StepSpawn[] = [];
	const asked: { text: string; choices: readonly string[] }[] = [];
	const calls: string[] = [];
	const panels: Panel[] = [];

	const host: Host = {
		todo: async (id) => ({ id, title: "Fix the docs", body, refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 1, runCap: 99, defaultKind: "Infer" }),
		spawn: async (params) => (spawns.push(params), { id: `agent-${spawns.length}` }),
		ask: async ({ text, choices }) => void asked.push({ text, choices }),
		send: async () => undefined,
		show: async (panel) => void panels.push(panel),
		stop: async (agent) => void calls.push(`stop ${agent}`),
		has: async () => true,
		ended: async () => ended,
		complete: async (id) => void calls.push(`complete ${id}`),
		handToUser: async () => undefined,
		takeBack: async (id) => void calls.push(`take back ${id}`),
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => {},
		commit: async (branch) => void calls.push(`commit ${branch}`),
		land: async (agent) => (calls.push(`land ${agent}`), { merged: true }),
		checkCommand: async () => "true",
		runCheck: async () => ({ ok: true, out: "" }),
		base: async () => "main",
		requiresPr: async () => false,
		push: async () => undefined,
		patchId: async () => "p",
		owned: async () => [1],
		load: async (id) => kept.get(id),
		save: async (id, record) => void kept.set(id, record),
	};

	return { spawns, asked, calls, panels, kept, runs: createRuns(host, { kinds, roles: { build: "BUILD", repro: "REPRO", plan: "PLAN", ideate: "IDEATE", "shape": "SHAPE" } }) };
};

const stopped = async (body = "Kind: docs") => {
	const made = world(body);

	await made.runs.owned(1);
	await made.runs.idle("agent-1");

	return made;
};

describe("HU139", () => {
	it("hu139_an_unreported_stop_asks_a_your_turn_question", async () => {
		const { asked, calls } = await stopped();

		expect(asked).toHaveLength(1);
		expect(asked[0]?.text).toBe("The Agent of building stopped without reporting how the step went.");
		expect(calls).toEqual([]);
	});

	it("hu139_the_question_row_is_not_a_stuck_row", async () => {
		const { panels } = await stopped();
		const last = panels.at(-1);

		expect(rowsOf(last)).toHaveLength(1);
		expect(last?.elements["wait-1"]).toMatchObject({ kind: "wait-row", tone: "waiting" });
		expect(last?.elements["wait-1-choice-0"]).toMatchObject({ kind: "button", label: "It finished" });
	});

	it("hu139_the_choices_and_their_order", async () => {
		expect((await stopped()).asked[0]?.choices).toEqual(FINISHED);
		expect((await stopped(CLEAR)).asked[0]?.choices).toEqual(["plan-ready", "needs-split", "plan-blocked", "Run again", "Stop"]);
	});

	it("hu139_a_repro_step_offers_no_finished_choice", async () => {
		const { asked } = await stopped("Kind: fix");

		expect(asked[0]?.choices).toEqual(["Run again", "Stop"]);
	});

	it("hu139_it_finished_commits_and_moves_on", async () => {
		const { runs, calls, asked } = await stopped();

		await runs.answered(1, { choice: "It finished" });

		expect(calls).toEqual(["commit hum/1", "land agent-1", "complete 1"]);
		expect(asked).toHaveLength(1);
	});

	it("hu139_run_again_starts_the_same_step", async () => {
		const { runs, spawns, calls } = await stopped();

		await runs.answered(1, { choice: "Run again" });

		expect(spawns).toHaveLength(2);
		expect(spawns[1]?.prompt).toBe(spawns[0]?.prompt);
		expect(calls).not.toContain("commit hum/1");
	});

	it("hu139_stop_stops_the_agent_and_the_todo", async () => {
		const { runs, spawns, calls, panels } = await stopped();

		await runs.answered(1, { choice: "Stop" });

		expect(calls).toContain("stop agent-1");
		expect(spawns).toHaveLength(1);
		expect(calls).not.toContain("complete 1");
		expect(rowsOf(panels.at(-1)).every((row) => !row.title.startsWith("#1") || row.chip !== "you")).toBe(true);
	});

	it("hu139_the_question_frees_the_place", async () => {
		const { runs, spawns } = await stopped();

		await runs.owned(2);

		expect(spawns.map((spawn) => spawn.todo)).toEqual([1, 2]);
	});

	it("hu139_an_unknown_answer_asks_again", async () => {
		const { runs, asked, spawns, calls } = await stopped();

		await runs.answered(1, { text: "hmm" });

		expect(asked).toHaveLength(2);
		expect(asked[1]?.choices).toEqual(FINISHED);
		expect(spawns).toHaveLength(1);
		expect(calls).toEqual([]);
	});

	it("hu139_a_later_report_closes_the_question", async () => {
		const { runs, calls } = await stopped();

		expect(await report(runs, "agent-1")).toEqual({ done: true });
		expect(calls).toEqual(["commit hum/1", "take back 1", "land agent-1", "complete 1"]);
	});

	it("hu139_one_open_question_for_an_agent", async () => {
		const { runs, asked } = await stopped();

		await runs.idle("agent-1");
		await runs.ended("agent-1", "done");

		expect(asked).toHaveLength(1);
	});

	it("hu139_a_waiting_agent_asks_nothing", async () => {
		const { runs, asked } = world();

		await runs.owned(1);

		expect(asked).toEqual([]);
	});

	it("hu139_a_talk_agent_that_ends_keeps_its_question", async () => {
		const { runs, asked } = world("Kind: feature");

		await runs.owned(1);
		await runs.ended("agent-1", "done");

		expect(asked).toHaveLength(1);
		expect(asked[0]?.text).toContain("Which way did the step go?");
	});

	it("hu139_an_agent_that_ended_while_hum_was_down_asks", async () => {
		const first = world();

		await first.runs.owned(1);

		const second = world("Kind: docs", "agent_exit", first.kept);

		await second.runs.restore();

		expect(second.asked).toHaveLength(1);
		expect(second.asked[0]?.choices).toEqual(FINISHED);
		expect(second.spawns).toHaveLength(0);
	});

	it("hu139_an_errored_end_keeps_its_questions", async () => {
		const { runs, asked } = world();

		await runs.owned(1);
		await runs.ended("agent-1", "error");

		expect(asked).toHaveLength(1);
		expect(asked[0]?.text).not.toContain("without reporting");
	});

	it("hu139_the_kind_picking_agent_needs_no_report", async () => {
		const { runs, spawns, asked } = world("Nothing names a kind here");

		await runs.owned(1);
		await runs.idle("agent-1");
		await runs.ended("agent-1", "done");

		expect(spawns).toHaveLength(1);
		expect(asked.map((each) => each.text).filter((text) => text.includes("without reporting"))).toEqual([]);
		expect(spawns[0]?.prompt).not.toContain("step-ended");
	});
});
