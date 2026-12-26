import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { createRuns, type Host, type Library, type StepSpawn } from "../src/run.ts";
import { Kind } from "../src/schema.ts";
import { report } from "./report.ts";

const read = (file: string) => readFileSync(new URL(`../${file}`, import.meta.url), "utf8");

const library: Library = { kinds: { fix: Kind.parse(JSON.parse(read("defaults/kinds/fix.json"))) }, roles: {} };

const fakeHost = (todosAtOnce = 2) => {
	const spawns: StepSpawn[] = [];
	const asks: { id: number; text: string; choices: readonly string[] }[] = [];
	const sent: { agent: string; body: string }[] = [];

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body: "Kind: fix", refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce, runCap: 8 }),
		spawn: async (params) => {
			spawns.push(params);

			return { id: `agent-${spawns.length}` };
		},
		ask: async (params) => void asks.push(params),
		send: async (agent, body) => void sent.push({ agent, body }),
		has: async () => true,
		complete: async () => undefined,
		handToUser: async () => undefined,
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => {},
	};

	return { host, spawns, asks, sent };
};

const toWait = async (todosAtOnce?: number) => {
	const fake = fakeHost(todosAtOnce);
	const runs = createRuns(fake.host, library);

	await runs.owned(7);
	await report(runs, "agent-1");
	await report(runs, "agent-2");

	return { ...fake, runs };
};

describe("HU24b", () => {
	it("hu24b_a_step_that_needs_the_user_asks_on_the_todo", async () => {
		const { asks, spawns } = await toWait();

		expect(asks).toEqual([{ id: 7, text: "Object to the repro, or let the fix go on", choices: ["Go on"] }]);
		expect(spawns).toHaveLength(2);
	});

	it("hu24b_answered_reaches_the_waiting_agent_as_a_message", async () => {
		const { runs, sent, spawns } = await toWait();

		await runs.answered(7, { text: "the repro misses a case" });

		expect(sent).toEqual([{ agent: "agent-2", body: "the repro misses a case" }]);
		expect(spawns).toHaveLength(3);
		expect(spawns[2]).toMatchObject({ todo: 7 });
	});

	it("hu24b_taken_and_lapsed_end_the_runs", async () => {
		const { runs, sent, spawns } = await toWait(1);

		await runs.owned(8);
		await runs.dropped(7);
		await runs.answered(7, { text: "late" });

		expect(sent).toEqual([]);
		expect(spawns.map((s) => s.todo)).toEqual([7, 7, 8]);

		await runs.dropped(8);
		await report(runs, "agent-3");

		expect(spawns).toHaveLength(3);
	});
});
