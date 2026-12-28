import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import type { Change } from "../src/decide/risk.ts";
import { createRuns, type Host, type StepSpawn } from "../src/run.ts";
import type { Saved } from "../src/saved.ts";
import { Kind } from "../src/schema.ts";
import { report } from "./report.ts";

const feature = Kind.parse(JSON.parse(readFileSync(new URL("../defaults/kinds/feature.json", import.meta.url), "utf8")));

const kind = Kind.parse({ ...feature, machine: { ...feature.machine, initial: "planning" } });

const quick = Kind.parse({ ...feature, machine: { id: "quick", version: "1", initial: "working", states: { working: { invoke: { src: "work", onDone: { target: "done" }, onError: { target: "stuck" } } }, stuck: { tags: ["stuck"] }, done: { type: "final" } } } });

const pad = JSON.stringify({ parts: [{ title: "first", body: "a\nKind: quick" }, { title: "second", body: "b\nKind: quick", waitsOn: [1] }] });

type Ran = { branch: string; onBase: boolean; at?: string | undefined };

const world = () => {
	const store = new Map<number, Saved>();
	const created: { id: number; title: string; body: string; blockers: readonly number[] }[] = [];
	const done = new Set<number>();
	const blocks = new Map<number, readonly number[]>();
	const ran: Ran[] = [];
	const brought: string[] = [];
	const asks: { id: number; text: string; choices: readonly string[] }[] = [];
	const completed: number[] = [];
	const spawns: StepSpawn[] = [];
	const control = { passes: (_ran: Ran) => true, conflicts: new Array<string>(), paths: new Array<string>(), crashAt: -1 };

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
		handToUser: async () => undefined,
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => undefined,
		base: async () => "main",
		head: async () => "split-sha",
		bring: async (branch) => (brought.push(branch), { conflicts: control.conflicts }),
		changes: async (): Promise<Change> => ({ paths: control.paths, size: 0, loosened: false, pinChanged: false }),
		checkCommand: async () => "check",
		runCheck: async ({ branch, onBase, at }) => {
			ran.push({ branch, onBase, at });

			return { ok: control.passes({ branch, onBase, at }), out: "boom" };
		},
		load: async (id) => store.get(id),
		save: async (id, record) => void (record === undefined ? store.delete(id) : store.set(id, JSON.parse(JSON.stringify(record)))),
		owned: async () => [...store.keys()],
		landed: async () => [...store].flatMap(([id, saved]) => (saved.landed === true ? [id] : [])),
		parts: {
			create: async ({ title, body, blockers }) => {
				if (created.length === control.crashAt) throw new Error("crash");

				const id = 10 + created.length;

				created.push({ id, title, body, blockers });

				return id;
			},
			own: async () => undefined,
			block: async (id, list) => void blocks.set(id, list),
			list: async () => new Map(created.map((part) => [part.id, { done: done.has(part.id), mine: true }] as const)),
		},
	};

	const start = () => createRuns(host, { kinds: { feature: kind, quick }, roles: {} });

	return { host, start, store, created, done, blocks, ran, brought, asks, completed, spawns, control };
};

const split = async (fx = world()) => {
	const runs = fx.start();

	await runs.owned(1);
	await runs.reported({ agent: "agent-1", event: "needs-split" });

	return { fx, runs };
};

const landAll = async (runs: ReturnType<typeof createRuns>, fx: ReturnType<typeof world>) => {
	for (const part of fx.created) {
		await runs.owned(part.id);
		await report(runs, `agent-${fx.spawns.length}`);
	}
};

describe("HU162", () => {
	it("hu162_the_joint_check_runs_on_the_newest_base_in_line", async () => {
		const { fx, runs } = await split();

		await landAll(runs, fx);

		expect(fx.brought).toEqual(["hum/1"]);
		expect(fx.ran).toEqual([{ branch: "hum/1", onBase: false, at: undefined }]);
	});

	it("hu162_a_passing_joint_check_ends_the_split_todo", async () => {
		const { fx, runs } = await split();

		await landAll(runs, fx);

		expect(fx.completed).toContain(1);
		expect(fx.spawns.every((spawn) => !spawn.prompt.includes("The parts checked together"))).toBe(true);
	});

	it("hu162_a_failing_joint_check_starts_the_fix_step_with_the_parts", async () => {
		const { fx, runs } = await split();

		fx.control.passes = ({ at }) => at !== undefined || false;
		await landAll(runs, fx);

		const fix = fx.spawns.at(-1);

		expect(fx.completed).not.toContain(1);
		expect(fix?.name).toContain("#1");
		expect(fix?.prompt).toContain("boom");
		expect(fix?.prompt).toContain("#10 first");
		expect(fix?.prompt).toContain("#11 second");
	});

	it("hu162_a_check_that_failed_at_the_split_commit_sticks", async () => {
		const { fx, runs } = await split();

		fx.control.passes = () => false;
		await landAll(runs, fx);

		expect(fx.ran.at(-1)).toEqual({ branch: "hum/1", onBase: false, at: "split-sha" });
		expect(fx.asks.at(-1)?.text).toContain("also fails on the base at the commit the Todo was split");
		expect(fx.completed).not.toContain(1);
	});

	it("hu162_a_check_that_passed_there_does_not", async () => {
		const { fx, runs } = await split();

		fx.control.passes = ({ at }) => at !== undefined;
		await landAll(runs, fx);

		expect(fx.ran.map((each) => each.at)).toEqual([undefined, undefined, "split-sha"]);
		expect(fx.asks.every((ask) => !ask.text.includes("also fails"))).toBe(true);
	});

	it("hu162_a_plan_change_is_kept_and_reviewed", async () => {
		const { fx, runs } = await split();

		fx.control.paths = ["src/plan.ts"];
		await landAll(runs, fx);

		expect(fx.completed).not.toContain(1);
		expect(fx.spawns.at(-1)?.name).toContain("Review");
	});

	it("hu162_a_conflicting_plan_change_starts_the_fix_step", async () => {
		const { fx, runs } = await split();

		fx.control.conflicts = ["a.ts"];
		await landAll(runs, fx);

		expect(fx.ran).toEqual([]);
		expect(fx.spawns.at(-1)?.name).toContain("Fix");
		expect(fx.spawns.at(-1)?.prompt).toContain("a.ts");
	});
});

describe("HU163", () => {
	it("hu163_a_crash_while_filing_files_none_twice", async () => {
		const fx = world();

		fx.control.crashAt = 1;
		await split(fx);
		fx.control.crashAt = -1;

		const saved = fx.store.get(1);

		if (saved?.run !== undefined) fx.store.set(1, { run: { ...saved.run, held: undefined, why: undefined } });

		const again = fx.start();

		await again.restore();

		expect(fx.created.map((part) => part.title)).toEqual(["first", "second"]);
	});

	it("hu163_a_restart_keeps_the_wait_and_the_question", async () => {
		const { fx } = await split();
		const again = fx.start();

		await again.restore();

		expect(fx.completed).toEqual([]);
		expect(fx.ran).toEqual([]);
		expect(fx.store.get(1)?.run?.parts?.map((part) => ({ title: part.title, body: part.body, answer: part.answer }))).toEqual([
			{ title: "first", body: "a\nKind: quick", answer: undefined },
			{ title: "second", body: "b\nKind: quick", answer: undefined },
		]);

		fx.done.add(10);
		await again.sweep();

		expect(fx.asks).toHaveLength(1);

		const third = fx.start();

		await third.restore();
		await third.sweep();

		expect(fx.asks).toHaveLength(1);
	});

	it("hu163_the_joint_check_starts_once_after_a_restart", async () => {
		const { fx, runs } = await split();

		await runs.owned(10);
		await report(runs, "agent-2");

		const again = fx.start();

		await again.restore();
		await again.owned(11);
		await report(again, `agent-${fx.spawns.length}`);
		await again.sweep();
		await again.sweep();

		expect(fx.ran).toHaveLength(1);
		expect(fx.completed.filter((id) => id === 1)).toEqual([1]);
	});

	it("hu163_a_removed_blocker_starts_no_early_joint_check", async () => {
		const { fx, runs } = await split();

		fx.blocks.set(1, []);
		await runs.sweep();

		expect(fx.ran).toEqual([]);
		expect(fx.brought).toEqual([]);
	});
});
