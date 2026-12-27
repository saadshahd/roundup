import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { createRuns, type Host, type Library, type StepSpawn } from "../src/run.ts";
import type { Saved } from "../src/saved.ts";
import { Kind } from "../src/schema.ts";
import { report } from "./report.ts";

const library: Library = { kinds: { fix: Kind.parse(JSON.parse(readFileSync(new URL("../defaults/kinds/fix.json", import.meta.url), "utf8"))) }, roles: {} };

const world = (failAfterSpawn: boolean) => {
	const kept = new Map<number, Saved>();
	const spawns: StepSpawn[] = [];
	let failing = false;
	let armed = failAfterSpawn;

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body: "Kind: fix", refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 3, runCap: 8 }),
		spawn: async (params) => {
			spawns.push(params);
			failing = armed;
			armed = false;

			return { id: `agent-${spawns.length}` };
		},
		ask: async () => undefined,
		send: async () => undefined,
		has: async () => true,
		complete: async () => undefined,
		handToUser: async () => undefined,
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => {},
		owned: async () => [7],
		started: async (group, name) => {
			const at = spawns.findLastIndex((s) => s.group?.key === group && s.name === name);

			return at < 0 ? undefined : `agent-${at + 1}`;
		},
		load: async (id) => kept.get(id),
		save: async (id, record) => {
			if (failing) {
				failing = false;
				throw new Error("hum was killed");
			}

			if (record === undefined) kept.delete(id);
			else kept.set(id, JSON.parse(JSON.stringify(record)));
		},
	};

	return { spawns, kept, restart: () => createRuns(host, library) };
};

describe("HU78", () => {
	it("hu78_a_crash_before_the_run_is_saved_adopts_the_started_agent", async () => {
		const { spawns, kept, restart } = world(true);

		await expect(restart().owned(7)).rejects.toThrow("killed");

		const again = restart();

		await again.restore();

		expect(spawns).toHaveLength(1);
		expect(kept.get(7)?.run).toMatchObject({ agent: "agent-1", log: ["run"] });

		await report(again, "agent-1");

		expect(spawns).toHaveLength(2);
	});

	it("hu78_no_started_agent_starts_the_step_once", async () => {
		const { spawns, restart } = world(false);

		await restart().restore();

		expect(spawns).toHaveLength(1);
	});

	it("hu78_an_adopted_agent_that_ended_counts_as_ended", async () => {
		const { spawns, kept, restart } = world(true);

		await expect(restart().owned(7)).rejects.toThrow();

		const again = restart();

		await again.restore();
		await report(again, "agent-1");

		expect(spawns.map((s) => s.todo)).toEqual([7, 7]);
		expect(kept.get(7)?.run?.state).toBe("confirming");
	});
});
