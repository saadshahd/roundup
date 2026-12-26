import { describe, expect, it } from "vitest";
import { createRuns, type Host, type StepSpawn } from "../src/run.ts";
import { Kind } from "../src/schema.ts";
import type { Saved } from "../src/saved.ts";
import docs from "../defaults/kinds/docs.json" with { type: "json" };
import { report } from "./report.ts";

const world = (failures: number) => {
	const spawns: StepSpawn[] = [];
	const asked: string[] = [];
	const handed: number[] = [];
	const kept = new Map<number, Saved | undefined>();
	let tries = 0;

	const host: Host = {
		todo: async (id) => ({ id, title: "Fix the docs", body: "Kind: docs", refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 1, runCap: 99 }),
		spawn: async (params) => {
			spawns.push(params);

			return { id: `agent-${spawns.length}` };
		},
		ask: async ({ text }) => void asked.push(text),
		send: async () => undefined,
		has: async () => true,
		complete: async () => undefined,
		handToUser: async (id) => void handed.push(id),
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => undefined,
		checkCommand: async () => "true",
		runCheck: async () => ({ ok: true, out: "" }),
		commit: async () => {
			tries += 1;

			if (tries <= failures) throw new Error("index.lock exists.");
		},
		load: async (id) => kept.get(id),
		save: async (id, record) => void kept.set(id, record),
	};

	return { spawns, asked, handed, kept, runs: createRuns(host, { kinds: { docs: Kind.parse(docs) }, roles: {} }) };
};

const stuck = async () => {
	const w = world(99);

	await w.runs.owned(1);
	await report(w.runs, "agent-1");

	return w;
};

describe("HU130", () => {
	it("hu130_a_commit_failed_three_times_offers_restart_and_stop", async () => {
		const w = await stuck();
		const record = w.kept.get(1);

		expect(record?.run?.held).toBe("stuck");
		expect(record?.run?.why).toContain("commit failed");
		expect(record?.ask).toEqual({ text: "", choices: ["Restart", "Stop"], cap: undefined });
		expect(w.asked).toEqual([]);
	});

	it("hu130_restart_after_a_stuck_commit_starts_the_step_again", async () => {
		const w = await stuck();

		await w.runs.answered(1, { choice: "Restart" });

		expect(w.spawns).toHaveLength(2);
		expect(w.kept.get(1)?.run?.held).toBeUndefined();
	});

	it("hu130_stop_after_a_stuck_commit_ends_the_run", async () => {
		const w = await stuck();

		await w.runs.answered(1, { choice: "Stop" });

		expect(w.handed).toEqual([1]);
		expect(w.spawns).toHaveLength(1);
	});

	it("hu130_a_commit_that_succeeds_on_the_third_try_is_not_stuck", async () => {
		const w = world(2);

		await w.runs.owned(1);
		await report(w.runs, "agent-1");

		expect(w.kept.get(1)?.run?.held).toBeUndefined();
		expect(w.asked).toEqual([]);
	});
});
