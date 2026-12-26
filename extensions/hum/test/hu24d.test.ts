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
	const living = new Set(["agent-1", "agent-2"]);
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
		has: async (agent) => living.has(agent),
		complete: async () => undefined,
		handToUser: async () => undefined,
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => {},
	};

	return { host, spawns, asks, sent, living };
};

const toWait = async () => {
	const fake = fakeHost();
	const runs = createRuns(fake.host, library);

	await runs.owned(7);
	await report(runs, "agent-1");
	await report(runs, "agent-2");

	return { ...fake, runs };
};

describe("HU24d", () => {
	it("hu24d_answered_reaches_a_living_agent", async () => {
		const { runs, sent, spawns } = await toWait();

		await runs.answered(7, { text: "the repro misses a case" });

		expect(sent).toEqual([{ agent: "agent-2", body: "the repro misses a case" }]);
		expect(spawns[2]?.prompt).not.toContain("the repro misses a case");
	});

	it("hu24d_answered_after_the_agent_ended_starts_a_new_step_with_the_answer", async () => {
		const { runs, sent, spawns, living } = await toWait();

		living.delete("agent-2");
		await runs.answered(7, { text: "the repro misses a case" });

		expect(sent).toEqual([]);
		expect(spawns).toHaveLength(3);
		expect(spawns[2]).toMatchObject({ todo: 7 });
		expect(spawns[2]?.prompt).toContain("the repro misses a case");
	});

	it("hu24d_an_answer_is_never_dropped", async () => {
		for (const alive of [true, false]) {
			const { runs, sent, spawns, living } = await toWait();

			if (!alive) living.delete("agent-2");

			await runs.answered(7, { text: "x" });

			expect(sent.length + spawns.length - 2).toBeGreaterThanOrEqual(1);
		}
	});
});
