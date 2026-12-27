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

const world = (body = "Kind: docs", ended?: string, kept = new Map<number, Saved | undefined>(), defaultKind = "Infer") => {
	const text = { body };
	const spawns: StepSpawn[] = [];
	const asked: { text: string; choices: readonly string[] }[] = [];
	const calls: string[] = [];
	const panels: Panel[] = [];

	const host: Host = {
		todo: async (id) => ({ id, title: "Fix the docs", body: text.body, refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 1, runCap: 99, defaultKind }),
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

	return { spawns, asked, calls, panels, kept, text, runs: createRuns(host, { kinds, roles: { build: "BUILD", repro: "REPRO", plan: "PLAN", ideate: "IDEATE", "shape": "SHAPE" } }) };
};

const silent = async (cause: Parameters<ReturnType<typeof world>["runs"]["stalled"]>[1], body = "Kind: docs", waitingOn: readonly string[] = []) => {
	const made = world(body);

	await made.runs.owned(1);
	await made.runs.stalled("agent-1", cause, waitingOn);

	return made;
};

describe("HU141", () => {
	it("hu141_a_stall_asks_which_step_and_why", async () => {
		const never = await silent("never-started");
		const asking = await silent("asking-at-startup");
		const quiet = await silent("quiet");

		expect(never.asked).toHaveLength(1);
		expect(never.asked[0]?.text).toBe("The Agent of building is silent: it has not started. Run again, or stop?");
		expect(asking.asked[0]?.text).toContain("asks a question at startup");
		expect(quiet.asked[0]?.text).toContain("no activity for ten minutes");
		expect(never.calls).toEqual([]);
	});

	it("hu141_the_choices_for_a_stall", async () => {
		expect((await silent("never-started")).asked[0]?.choices).toEqual(["Run again", "Stop"]);
		expect((await silent("asking-at-startup")).asked[0]?.choices).toEqual(["Run again", "Stop"]);
	});

	it("hu141_it_finished_comes_last_for_quiet_and_waiting", async () => {
		expect((await silent("quiet")).asked[0]?.choices).toEqual(["Run again", "Stop", "It finished"]);
		expect((await silent("waiting")).asked[0]?.choices).toEqual(["Run again", "Stop", "It finished"]);
	});

	it("hu141_the_question_names_the_startup_question_and_the_wait", async () => {
		const { asked } = await silent("waiting", "Kind: docs", ["agent-9", "a wake"]);

		expect((await silent("asking-at-startup")).asked[0]?.text).toContain("waits for an answer in its Terminal");
		expect(asked[0]?.text).toContain("waits on agent-9, a wake");
	});

	it("hu141_a_later_idle_opens_no_second_question", async () => {
		const { runs, asked } = await silent("quiet");

		await runs.idle("agent-1");
		await runs.stalled("agent-1", "quiet");

		expect(asked).toHaveLength(1);
	});

	it("hu141_a_later_report_closes_the_question", async () => {
		const { runs, calls } = await silent("quiet");

		expect(await report(runs, "agent-1")).toEqual({ done: true });
		expect(calls).toContain("complete 1");
	});

	it("hu141_run_again_starts_the_same_step", async () => {
		const { runs, spawns } = await silent("never-started");

		await runs.answered(1, { choice: "Run again" });

		expect(spawns).toHaveLength(2);
		expect(spawns[1]?.prompt).toBe(spawns[0]?.prompt);
	});

	it("hu141_stop_stops_the_agent", async () => {
		const { runs, calls, spawns } = await silent("asking-at-startup");

		await runs.answered(1, { choice: "Stop" });

		expect(calls).toContain("stop agent-1");
		expect(spawns).toHaveLength(1);
	});

	it("hu141_it_finished_commits_and_moves_on", async () => {
		const { runs, calls } = await silent("quiet");

		await runs.answered(1, { choice: "It finished" });

		expect(calls).toEqual(["commit hum/1", "land agent-1", "complete 1"]);
	});

	it("hu141_an_unknown_answer_asks_again", async () => {
		const { runs, asked, spawns } = await silent("never-started");

		await runs.answered(1, { text: "hmm" });

		expect(asked).toHaveLength(2);
		expect(spawns).toHaveLength(1);
	});

	it("hu141_a_talk_step_also_gets_the_question", async () => {
		const { asked } = await silent("quiet", "Kind: feature");

		expect(asked).toHaveLength(1);
		expect(asked[0]?.choices.slice(0, 2)).toEqual(["Run again", "Stop"]);
	});

	it("hu141_a_talk_step_offers_no_finished_choice", async () => {
		expect((await silent("quiet", "Kind: feature")).asked[0]?.choices).toEqual(["Run again", "Stop"]);
		expect((await silent("waiting", "Kind: feature")).asked[0]?.choices).toEqual(["Run again", "Stop"]);
	});

	it("hu141_a_later_idle_alone_opens_no_second_question", async () => {
		const { runs, asked, calls } = await silent("quiet");

		await runs.idle("agent-1");

		expect(asked).toHaveLength(1);
		expect(calls).toEqual([]);
	});

	it("hu141_a_terminal_answer_leaves_the_question", async () => {
		const { runs, asked, calls, spawns } = await silent("asking-at-startup");

		await runs.idle("agent-1");
		await runs.ended("agent-1", "done");

		expect(asked).toHaveLength(1);
		expect(spawns).toHaveLength(1);
		expect(calls).toEqual([]);
		expect(await report(runs, "agent-1")).toEqual({ done: true });
	});

	it("hu141_a_silent_kind_picking_agent_is_read_as_ended", async () => {
		const made = world("", undefined, undefined, "Infer");

		await made.runs.owned(1);
		made.text.body = "Kind: docs";
		await made.runs.stalled("agent-1", "quiet");

		expect(made.asked).toEqual([]);
		expect(made.spawns).toHaveLength(2);
		await made.runs.stalled("agent-1", "quiet");
		expect(made.asked).toEqual([]);

		const none = world("");

		await none.runs.owned(1);
		await none.runs.stalled("agent-1", "never-started");

		expect(none.asked.map(({ text }) => text)).toEqual(["Which kind of work is this?"]);
		expect(none.spawns).toHaveLength(1);
	});

	it("hu141_an_agent_hum_does_not_hold_is_not_asked_about", async () => {
		const { runs, asked } = world();

		await runs.owned(1);
		await runs.stalled("agent-other", "quiet");

		expect(asked).toEqual([]);
	});
});
