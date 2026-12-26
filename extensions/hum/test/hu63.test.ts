import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { createRuns, type Host, type Library, type StepSpawn } from "../src/run.ts";
import { Kind } from "../src/schema.ts";
import { report } from "./report.ts";

const read = (file: string) => JSON.parse(readFileSync(new URL(`../${file}`, import.meta.url), "utf8"));

const kind = Kind.parse(read("defaults/kinds/fix.json"));

const short = Kind.parse({
	...kind,
	machine: {
		id: "short",
		version: "1",
		initial: "working",
		states: {
			working: { invoke: { src: "work", onDone: { target: "done" }, onError: { target: "stuck" } } },
			stuck: { tags: ["stuck"] },
			done: { type: "final" },
		},
	},
});

const states = short.machine.states;

const two = Kind.parse({ ...short, machine: { ...short.machine, id: "two", states: { ...states, working: { invoke: { src: "work", onDone: { target: "second" }, onError: { target: "stuck" } } }, second: { invoke: { src: "work", onDone: { target: "done" }, onError: { target: "stuck" } } } } } });

const library: Library = { kinds: { fix: short, other: short, two }, roles: {} };

const setup = (body = "Kind: fix", runCap = 8, todosAtOnce = 1) => {
	const spawns: StepSpawn[] = [];
	const asks: { id: number; text: string; choices: readonly string[] }[] = [];
	const completed: number[] = [];
	const handed: number[] = [];

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body, refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce, runCap }),
		spawn: async (params) => {
			spawns.push(params);

			return { id: `agent-${spawns.length}` };
		},
		ask: async (params) => void asks.push(params),
		send: async () => undefined,
		has: async () => false,
		complete: async (id) => void completed.push(id),
		handToUser: async (id) => void handed.push(id),
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => undefined,
	};

	return { runs: createRuns(host, library), spawns, asks, completed, handed };
};

describe("HU63", () => {
	it("hu63_done_completes_the_todo", async () => {
		const { runs, spawns, completed } = setup();

		await runs.owned(1);
		await runs.owned(2);

		expect(spawns.map((s) => s.todo)).toEqual([1]);

		await report(runs, "agent-1");

		expect(completed).toEqual([1]);
		expect(spawns.map((s) => s.todo)).toEqual([1, 2]);
	});

	it("hu63_stuck_asks_run_again_or_stop", async () => {
		const { runs, asks, completed } = setup();

		await runs.owned(1);
		await runs.ended("agent-1", "error");

		expect(asks).toEqual([{ id: 1, text: expect.stringContaining("working"), choices: ["Run again", "Stop"] }]);
		expect(completed).toEqual([]);
	});

	it("hu63_run_again_starts_afresh", async () => {
		const { runs, spawns } = setup("Kind: fix", 2);

		await runs.owned(1);
		await runs.ended("agent-1", "error");
		await runs.answered(1, { choice: "Run again" });

		expect(spawns).toHaveLength(2);

		await runs.ended("agent-2", "error");
		await runs.answered(1, { choice: "Run again" });

		expect(spawns).toHaveLength(3);
	});

	it("hu63_stop_leaves_the_todo_with_the_user", async () => {
		const { runs, spawns, handed } = setup();

		await runs.owned(1);
		await runs.ended("agent-1", "error");
		await runs.answered(1, { choice: "Stop" });
		await report(runs, "agent-1");

		expect(handed).toEqual([1]);
		expect(spawns).toHaveLength(1);
	});

	it("hu63_the_kind_answer_starts_that_kind", async () => {
		const { runs, spawns, asks } = setup("no kind");

		await runs.owned(1);

		expect(asks).toHaveLength(1);

		await runs.answered(1, { choice: "other" });

		expect(spawns.map((s) => s.todo)).toEqual([1]);
	});

	it("hu63_an_answer_naming_no_kind_asks_again", async () => {
		const { runs, spawns, asks } = setup("no kind");

		await runs.owned(1);
		await runs.answered(1, { text: "whatever you think" });

		expect(spawns).toEqual([]);
		expect(asks).toHaveLength(2);

		await runs.answered(1, { text: "please run it as fix" });

		expect(spawns).toHaveLength(1);
	});

	it("hu63_continue_goes_on_with_a_fresh_count", async () => {
		const { runs, spawns, asks } = setup("Kind: two", 1);

		await runs.owned(1);
		await report(runs, "agent-1");

		expect(asks.at(-1)?.choices).toEqual(["Continue", "Stop"]);
		expect(spawns).toHaveLength(1);

		await runs.answered(1, { choice: "Continue" });

		expect(spawns).toHaveLength(2);

		await report(runs, "agent-2");

		expect(asks.at(-1)?.choices).toEqual(["Continue", "Stop"]);
	});

	it("hu63_cap_stop_leaves_the_todo_with_the_user", async () => {
		const { runs, spawns, handed } = setup("Kind: two", 1);

		await runs.owned(1);
		await report(runs, "agent-1");
		await runs.answered(1, { choice: "Stop" });

		expect(handed).toEqual([1]);
		expect(spawns).toHaveLength(1);
	});
});
