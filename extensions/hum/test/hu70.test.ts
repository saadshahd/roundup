import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { createRuns, type Host, type Library, type StepSpawn } from "../src/run.ts";
import type { Saved } from "../src/saved.ts";
import { Kind } from "../src/schema.ts";

const read = (file: string) => readFileSync(new URL(`../${file}`, import.meta.url), "utf8");

const library: Library = { kinds: { fix: Kind.parse(JSON.parse(read("defaults/kinds/fix.json"))) }, roles: {} };

/** `$.store` and roundup's Todos outlive each hum: a restarted hum is a new `createRuns` on the same `kept` and `owner`. */
const world = (owner: number[] = []) => {
	const kept = new Map<number, Saved>();
	const spawns: StepSpawn[] = [];
	const asks: { id: number; text: string; choices: readonly string[] }[] = [];
	const sent: { agent: string; body: string }[] = [];
	const shown: string[][] = [];
	const atAct: { act: string; state: string | undefined; ask: boolean }[] = [];

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body: "Kind: fix", refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 3, runCap: 8 }),
		spawn: async (params) => {
			atAct.push({ act: "spawn", state: kept.get(params.todo)?.run?.state, ask: kept.get(params.todo)?.ask !== undefined });
			spawns.push(params);

			return { id: `agent-${spawns.length}` };
		},
		ask: async (params) => {
			atAct.push({ act: "ask", state: kept.get(params.id)?.run?.state, ask: kept.get(params.id)?.ask !== undefined });
			asks.push(params);
		},
		send: async (agent, body) => void sent.push({ agent, body }),
		show: async (panel) => void shown.push(JSON.stringify(panel).match(/Go on/) ? ["objecting"] : []),
		has: async () => true,
		complete: async () => undefined,
		handToUser: async () => undefined,
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => {},
		owned: async () => owner,
		load: async (id) => kept.get(id),
		save: async (id, record) => void (record === undefined ? kept.delete(id) : kept.set(id, JSON.parse(JSON.stringify(record)))),
	};

	return { host, kept, spawns, asks, sent, shown, atAct, restart: () => createRuns(host, library) };
};

describe("HU70", () => {
	it("hu70_each_run_is_saved_before_hum_acts", async () => {
		const { atAct, kept, restart } = world([7]);
		const runs = restart();

		await runs.owned(7);
		await runs.ended("agent-1", "done");
		await runs.ended("agent-2", "done");

		expect(atAct).toEqual([
			{ act: "spawn", state: "reproducing", ask: false },
			{ act: "spawn", state: "confirming", ask: false },
			{ act: "ask", state: "objecting", ask: true },
		]);
		expect(kept.get(7)?.run).toMatchObject({ kind: "fix", state: "objecting", talks: true, log: ["run", "run"] });
	});

	it("hu70_a_restarted_hum_takes_its_todos_back", async () => {
		const { spawns, kept, restart } = world([7, 8]);
		const first = restart();

		await first.owned(7);
		await first.ended("agent-1", "done");

		expect(spawns.map((s) => s.todo)).toEqual([7, 7]);

		await restart().restore();

		expect(spawns.map((s) => s.todo)).toEqual([7, 7, 8]);
		expect(kept.get(7)?.run?.state).toBe("confirming");
		expect(kept.get(8)?.run?.state).toBe("reproducing");
	});

	it("hu70_a_running_step_agent_is_adopted", async () => {
		const { spawns, restart } = world([7]);

		await restart().owned(7);

		const again = restart();

		await again.restore();
		await again.owned(7);

		expect(spawns).toHaveLength(1);

		await again.ended("agent-1", "done");

		expect(spawns).toHaveLength(2);
	});

	it("hu70_an_agent_that_ended_while_hum_was_down_counts_as_ended", async () => {
		const { spawns, restart } = world([7]);

		await restart().owned(7);

		const again = restart();

		await again.restore();

		expect(spawns).toHaveLength(1);

		await again.ended("agent-1", "done");
		await again.ended("agent-1", "done");

		expect(spawns.map((s) => s.todo)).toEqual([7, 7]);
	});

	it("hu70_an_open_question_survives_a_restart", async () => {
		const { asks, sent, spawns, shown, restart } = world([7]);
		const first = restart();

		await first.owned(7);
		await first.ended("agent-1", "done");
		await first.ended("agent-2", "done");

		const again = restart();

		await again.restore();

		expect(asks).toHaveLength(1);
		expect(shown.at(-1)).toEqual(["objecting"]);

		await again.answered(7, { choice: "Go on" });

		expect(sent).toEqual([{ agent: "agent-2", body: "Go on" }]);
		expect(spawns).toHaveLength(3);
		expect(spawns[2]).toMatchObject({ todo: 7 });
	});
});
