import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { createRuns, type Host, type Library, type StepSpawn } from "../src/run.ts";
import { Kind } from "../src/schema.ts";
import { report } from "./report.ts";

const fix = Kind.parse(JSON.parse(readFileSync(new URL("../defaults/kinds/fix.json", import.meta.url), "utf8")));

const states = { stuck: { tags: ["stuck"] }, done: { type: "final" } };

const step = (to: string) => ({ invoke: { src: "work", onDone: { target: to }, onError: { target: "stuck" } } });

const two = Kind.parse({ ...fix, machine: { id: "two", version: "1", initial: "working", states: { ...states, working: step("second"), second: step("done") } } });

const library: Library = { kinds: { two }, roles: {} };

const setup = () => {
	const spawns: StepSpawn[] = [];

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body: "Kind: two", refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 1, runCap: 1 }),
		spawn: async (params) => {
			spawns.push(params);

			return { id: `agent-${spawns.length}` };
		},
		ask: async () => undefined,
		send: async () => undefined,
		has: async () => false,
		complete: async () => undefined,
		handToUser: async () => undefined,
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => undefined,
	};

	return { runs: createRuns(host, library), spawns };
};

describe("HU63b", () => {
	it("hu63b_continue_waits_for_a_place_at_the_todos_at_once_limit", async () => {
		const { runs, spawns } = setup();

		await runs.owned(1);
		await runs.owned(2);
		await report(runs, "agent-1");

		expect(spawns.map((s) => s.todo)).toEqual([1, 2]);

		await runs.answered(1, { choice: "Continue" });

		expect(spawns.map((s) => s.todo)).toEqual([1, 2]);
	});

	it("hu63b_a_freed_place_starts_the_continued_todo", async () => {
		const { runs, spawns } = setup();

		await runs.owned(1);
		await runs.owned(2);
		await report(runs, "agent-1");
		await runs.answered(1, { choice: "Continue" });
		await report(runs, "agent-2");

		expect(spawns.map((s) => s.todo)).toEqual([1, 2, 1]);
	});
});
