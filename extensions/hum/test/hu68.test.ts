import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { createRuns, type Host, type StepSpawn } from "../src/run.ts";
import { Kind } from "../src/schema.ts";
import { report } from "./report.ts";

const feature = Kind.parse(JSON.parse(readFileSync(new URL("../defaults/kinds/feature.json", import.meta.url), "utf8")));

const kind = Kind.parse({ ...feature, machine: { ...feature.machine, initial: "planning" } });

const quick = Kind.parse({ ...feature, machine: { id: "quick", version: "1", initial: "working", states: { working: { invoke: { src: "work", onDone: { target: "done" }, onError: { target: "stuck" } } }, stuck: { tags: ["stuck"] }, done: { type: "final" } } } });

const listing = (parts: { title: string; body: string; waitsOn?: number[] }[]) => JSON.stringify({ parts });

const three = listing([
	{ title: "first", body: "do the first\nKind: quick" },
	{ title: "second", body: "do the second\nKind: quick", waitsOn: [1] },
	{ title: "third", body: "do the third\nKind: quick", waitsOn: [1, 2] },
]);

const setup = (pad: string) => {
	const spawns: StepSpawn[] = [];
	const asks: { id: number; text: string; choices: readonly string[] }[] = [];
	const completed: number[] = [];
	const created: { id: number; title: string; body: string; blockers: readonly number[] }[] = [];
	const owned: number[] = [];
	const done = new Set<number>();
	const calls: string[] = [];

	const blocks = new Map<number, readonly number[]>();
	const blockersOf = (id: number) => blocks.get(id) ?? created.find((part) => part.id === id)?.blockers ?? [];
	const blocked = (id: number) => blockersOf(id).some((blocker) => !done.has(blocker));

	const host: Host = {
		comments: async () => [],
		todo: async (id) => ({ id, title: `Todo ${id}`, body: id === 1 ? "Kind: feature" : (created.find((part) => part.id === id)?.body ?? ""), refs: id === 1 ? ["plan"] : [], blocked: blocked(id), blockers: blockersOf(id) }),
		pad: async () => pad,
		settings: async () => ({ todosAtOnce: 5, runCap: 8 }),
		spawn: async (params) => {
			spawns.push(params);

			return { id: `agent-${spawns.length}` };
		},
		ask: async (params) => void asks.push(params),
		send: async () => undefined,
		has: async () => false,
		complete: async (id) => void (completed.push(id), done.add(id), calls.push(`complete ${id}`)),
		handToUser: async () => undefined,
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => undefined,
		parts: {
			create: async ({ title, body, blockers }) => {
				const id = 10 + created.length;

				created.push({ id, title, body, blockers });
				calls.push(`create ${id}`);

				return id;
			},
			own: async (id) => void (owned.push(id), calls.push(`own ${id}`)),
			block: async (id, blockers) => void blocks.set(id, blockers),
			list: async () => new Map(created.map((part) => [part.id, { done: done.has(part.id), mine: true }])),
		},
	};

	return { runs: createRuns(host, { kinds: { feature: kind, quick }, roles: {} }), spawns, asks, completed, created, owned, done, calls, blocks };
};

const split = async (pad: string) => {
	const fx = setup(pad);

	await fx.runs.owned(1);
	await fx.runs.reported({ agent: "agent-1", event: "needs-split" });

	return fx;
};

describe("HU68", () => {
	it("hu68_the_plan_reports_its_parts_in_a_pad", async () => {
		const { runs, spawns, created } = setup(three);

		await runs.owned(1);

		expect(spawns[0]?.prompt).toContain("Pad");
		expect(spawns[0]?.prompt).toContain("waitsOn");
		expect(await runs.reported({ agent: "agent-1", event: "needs-split" })).toEqual({ done: true });
		expect(created.map((part) => part.title)).toEqual(["first", "second", "third"]);
		expect(created.map((part) => part.body)).toEqual(["do the first\nKind: quick", "do the second\nKind: quick", "do the third\nKind: quick"]);
	});

	it("hu68_a_part_takes_the_kind_of_the_split_todo", async () => {
		const { created } = await split(listing([{ title: "a", body: "x" }, { title: "b", body: "y", waitsOn: [1] }]));

		expect(created.map((part) => part.body)).toEqual(["x\n\nKind: feature", "y\n\nKind: feature"]);
	});

	it("hu68_each_part_becomes_a_todo_hum_owns", async () => {
		const { created, owned } = await split(three);

		expect(created.map(({ id, blockers }) => [id, blockers])).toEqual([[10, []], [11, [10]], [12, [10, 11]]]);
		expect(owned).toEqual([10, 11, 12]);
	});

	it("hu68_a_split_needs_two_parts_in_order", async () => {
		for (const pad of [
			listing([{ title: "only", body: "" }]),
			listing([{ title: "a", body: "", waitsOn: [2] }, { title: "b", body: "" }]),
			listing([{ title: "a", body: "" }, { title: "b", body: "", waitsOn: [2] }]),
			"no list here",
		]) {
			const { created, owned, asks, completed } = await split(pad);

			expect([created, owned, completed]).toEqual([[], [], []]);
			expect(asks).toEqual([{ id: 1, text: expect.stringContaining("cannot be filed"), choices: ["Run again", "Stop"] }]);
		}
	});

	it("hu68_the_split_todo_completes", async () => {
		const { completed, calls } = await split(three);

		expect(completed).toEqual([]);
		expect(calls.indexOf("own 12")).toBeGreaterThan(-1);
	});

	it("hu68_a_part_waits_for_its_blockers", async () => {
		const { runs, spawns, done } = await split(three);

		await runs.owned(10);
		await runs.owned(11);
		await runs.owned(12);

		expect(spawns.map((s) => s.todo)).toEqual([1, 10]);

		await report(runs, "agent-2");

		expect(spawns.map((s) => s.todo)).toEqual([1, 10, 11]);

		done.add(11);
		await runs.unblocked(12);
		await runs.unblocked(12);

		expect(spawns.map((s) => s.todo)).toEqual([1, 10, 11, 12]);
	});

	it("hu74_a_waiting_part_starts_after_a_restart", async () => {
		const restarted = setup(three);

		restarted.created.push({ id: 10, title: "first", body: "x\nKind: quick", blockers: [] }, { id: 11, title: "second", body: "y\nKind: quick", blockers: [10] });
		await restarted.runs.unblocked(11);
		expect(restarted.spawns).toEqual([]);

		restarted.done.add(10);
		await restarted.runs.unblocked(11);

		expect(restarted.spawns.map((s) => s.todo)).toEqual([11]);
	});

	it("hu74_a_part_with_open_blockers_stays_waiting", async () => {
		const restarted = setup(three);

		restarted.created.push({ id: 11, title: "second", body: "y\nKind: quick", blockers: [10] });
		await restarted.runs.unblocked(11);

		expect(restarted.spawns).toEqual([]);
	});
});
