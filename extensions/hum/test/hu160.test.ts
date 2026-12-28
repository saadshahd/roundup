import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { createRuns, type Host, type StepSpawn } from "../src/run.ts";
import { Kind } from "../src/schema.ts";
import { report } from "./report.ts";

const feature = Kind.parse(JSON.parse(readFileSync(new URL("../defaults/kinds/feature.json", import.meta.url), "utf8")));

const kind = Kind.parse({ ...feature, machine: { ...feature.machine, initial: "planning" } });

const quick = Kind.parse({ ...feature, machine: { id: "quick", version: "1", initial: "working", states: { working: { invoke: { src: "work", onDone: { target: "done" }, onError: { target: "stuck" } } }, stuck: { tags: ["stuck"] }, done: { type: "final" } } } });

const pad = JSON.stringify({ parts: [{ title: "first", body: "a\nKind: quick" }, { title: "second", body: "b\nKind: quick", waitsOn: [1] }, { title: "third", body: "c\nKind: quick", waitsOn: [1, 2] }] });

const setup = () => {
	const spawns: StepSpawn[] = [];
	const asks: { id: number; text: string; choices: readonly string[] }[] = [];
	const completed: number[] = [];
	const created: { id: number; title: string; body: string; blockers: readonly number[] }[] = [];
	const done = new Set<number>();
	const gone = new Set<number>();
	const handed: number[] = [];
	const blocks = new Map<number, readonly number[]>();
	let panel: Panel | undefined;

	const blockersOf = (id: number) => blocks.get(id) ?? created.find((part) => part.id === id)?.blockers ?? [];

	const host: Host = {
		comments: async () => [],
		todo: async (id) => ({ id, title: id === 1 ? "Split me" : `Todo ${id}`, body: id === 1 ? "Kind: feature" : (created.find((part) => part.id === id)?.body ?? ""), refs: id === 1 ? ["plan"] : [], blocked: blockersOf(id).some((blocker) => !done.has(blocker)), blockers: blockersOf(id) }),
		pad: async () => pad,
		settings: async () => ({ todosAtOnce: 5, runCap: 8 }),
		spawn: async (params) => (spawns.push(params), { id: `agent-${spawns.length}` }),
		ask: async (params) => void asks.push(params),
		send: async () => undefined,
		has: async () => false,
		complete: async (id) => void (completed.push(id), done.add(id)),
		handToUser: async (id) => void handed.push(id),
		checkCommand: async () => "check",
		runCheck: async () => ({ ok: true, out: "" }),
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => undefined,
		show: async (next) => void (panel = next),
		parts: {
			create: async ({ title, body, blockers }) => {
				const id = 10 + created.length;

				created.push({ id, title, body, blockers });

				return id;
			},
			own: async () => undefined,
			block: async (id, blockers) => void blocks.set(id, blockers),
			list: async () => new Map(created.flatMap((part) => (gone.has(part.id) ? [] : [[part.id, { done: done.has(part.id), mine: true }] as const]))),
		},
	};

	return { runs: createRuns(host, { kinds: { feature: kind, quick }, roles: {} }), spawns, asks, completed, created, done, gone, handed, blocks, panel: () => JSON.stringify(panel) };
};

const split = async () => {
	const fx = setup();

	await fx.runs.owned(1);
	await fx.runs.reported({ agent: "agent-1", event: "needs-split" });

	return fx;
};

describe("HU160", () => {
	it("hu160_feature_json_waits_for_the_parts", () => {
		expect(feature.machine.states.splitting?.invoke?.onDone).toEqual([{ target: "parting" }]);
		expect(feature.machine.states.parting?.invoke?.src).toBe("parts");
	});

	it("hu160_filing_keeps_the_split_todo_open_and_frees_its_place", async () => {
		const { runs, completed, blocks, spawns } = await split();

		expect(completed).toEqual([]);
		expect(blocks.get(1)).toEqual([10, 11, 12]);

		await runs.owned(10);
		expect(spawns.map((spawn) => spawn.todo)).toEqual([1, 10]);
	});

	it("hu160_the_waits_on_count", async () => {
		const fx = await split();

		expect(fx.panel()).toContain("Waits on 3 of 3 parts");

		await fx.runs.owned(10);
		fx.done.add(10);
		await report(fx.runs, "agent-2");

		expect(fx.panel()).toContain("Waits on 2 of 3 parts");
	});

	it("hu160_the_split_todo_ends_when_its_parts_have_landed", async () => {
		const fx = await split();

		for (const [at, part] of [10, 11, 12].entries()) {
			await fx.runs.owned(part);
			await report(fx.runs, `agent-${at + 2}`);
		}

		expect(fx.completed).toEqual([10, 11, 12, 1]);
	});
});

describe("HU161", () => {
	it("hu161_a_hand_completed_part_is_found_by_the_tick", async () => {
		const fx = await split();

		fx.done.add(10);
		await fx.runs.sweep();

		expect(fx.asks).toEqual([{ id: 1, text: expect.stringContaining('Part "first" (#10) was completed by hand'), choices: ["Go on without it", "Run it again", "Stop"] }]);

		await fx.runs.sweep();
		expect(fx.asks).toHaveLength(1);
	});

	it("hu161_go_on_without_it_frees_the_waiters", async () => {
		const fx = await split();

		fx.gone.add(10);
		await fx.runs.sweep();
		await fx.runs.answered(1, { choice: "Go on without it" });

		expect(fx.blocks.get(1)).toEqual([11, 12]);
		expect(fx.blocks.get(11)).toEqual([]);
		expect(fx.blocks.get(12)).toEqual([11]);
	});

	it("hu161_run_it_again_files_a_deleted_part_anew", async () => {
		const fx = await split();

		fx.gone.add(10);
		await fx.runs.sweep();
		await fx.runs.answered(1, { choice: "Run it again" });

		expect(fx.created[3]).toMatchObject({ id: 13, title: "first", body: "a\nKind: quick" });
		expect(fx.blocks.get(1)).toEqual([13, 11, 12]);
		expect(fx.blocks.get(11)).toEqual([13]);
	});

	it("hu161_the_question_names_part_and_cause_and_several_ask_in_turn", async () => {
		const fx = await split();

		fx.gone.add(10);
		fx.done.add(11);
		await fx.runs.sweep();
		await fx.runs.answered(1, { choice: "Go on without it" });

		expect(fx.asks.map((ask) => ask.text)).toEqual([expect.stringContaining('"first" (#10) was deleted'), expect.stringContaining('"second" (#11) was completed by hand')]);
	});

	it("hu161_stop_drops_the_whole_tree", async () => {
		const fx = await split();

		await fx.runs.halted(1);

		expect(fx.handed.sort()).toEqual([1, 10, 11, 12]);
	});
});

describe("HU160 path and landing", () => {
	it("hu160_the_split_path", async () => {
		const fx = await split();

		expect(fx.panel()).toContain("Split into 3 parts");
		expect(fx.panel()).toContain("Only after its parts do.");
	});

	it("hu160_a_part_names_its_whole", async () => {
		const fx = await split();

		await fx.runs.owned(10);

		expect(fx.panel()).toContain("Part 1 of 3 of #1");
		expect(fx.panel()).toContain("part of #1");
		expect(fx.spawns.at(-1)?.group?.name).toMatch(/part of #1$/);
	});
});
