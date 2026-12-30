import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { createRuns, type Host } from "../src/run.ts";
import { Kind } from "../src/schema.ts";
import { rowsOf } from "./panel.ts";
import { report } from "./report.ts";

const docs = JSON.parse(readFileSync(new URL("../defaults/kinds/docs.json", import.meta.url), "utf8"));

const kind = Kind.parse(Object.assign(structuredClone(docs), {}));

const talking = structuredClone(docs);

talking.machine.states.building.invoke.onDone = { target: "asking" };

type Setup = { todosAtOnce?: number; order?: number[]; blockers?: Record<number, number[]>; talks?: boolean };

const setup = ({ todosAtOnce = 2, order = [], blockers = {}, talks = false }: Setup = {}) => {
	const panels: Panel[] = [];
	const spawned: number[] = [];
	let n = 0;

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body: "Kind: docs", refs: [], blocked: blockers[id] !== undefined, blockers: blockers[id] ?? [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce, runCap: 99 }),
		spawn: async (params) => {
			spawned.push(params.todo);

			return { id: `agent-${++n}` };
		},
		ask: async () => undefined,
		send: async () => undefined,
		show: async (panel) => void panels.push(panel),
		complete: async () => undefined,
		handToUser: async () => undefined,
		openPr: async () => ({ number: 1 }),
		armAutoMerge: async () => undefined,
		has: async () => false,
		order: async () => order,
	};

	return { panels, spawned, runs: createRuns(host, { kinds: { docs: Kind.parse(talks ? talking : kind) }, roles: {} }) };
};

const last = (panels: Panel[]) => panels.at(-1);

const rootOf = (panel: Panel | undefined) => {
	const root = panel?.elements.root;

	return root?.kind === "stack" ? root.children : [];
};

describe("HU125", () => {
	it("hu125_the_first_ready_todo_in_list_order_starts", async () => {
		const { spawned, runs } = setup({ todosAtOnce: 1, order: [3, 1, 2] });

		await runs.owned(1);
		await runs.owned(2);
		await runs.owned(3);

		expect(spawned).toEqual([1]);

		await report(runs, "agent-1");

		expect(spawned).toEqual([1, 3]);
	});

	it("hu125_dragging_in_the_todo_list_changes_who_starts", async () => {
		const order = [1, 2, 3];
		const { spawned, runs } = setup({ todosAtOnce: 1, order });

		for (const id of [1, 2, 3]) await runs.owned(id);

		order.splice(0, 3, 1, 3, 2);
		await report(runs, "agent-1");

		expect(spawned).toEqual([1, 3]);
	});

	it("hu159_a_blocked_todo_is_listed_and_never_starts", async () => {
		const { panels, spawned, runs } = setup({ todosAtOnce: 2, blockers: { 2: [1] } });

		await runs.owned(1);
		await runs.owned(2);

		expect(spawned).toEqual([1]);
		expect(rowsOf(last(panels)).map((row) => row.title)).toEqual(["#1 Todo 1", "#2 Todo 2"]);
	});

	it("hu125_a_queued_todo_says_what_it_waits_for", async () => {
		const { panels, runs } = setup({ todosAtOnce: 1 });

		for (const id of [1, 2, 3]) await runs.owned(id);

		const rows = rowsOf(last(panels));

		expect(rows.map((row) => row.chip)).toEqual(["Agent", "next", "2nd in line"]);
		expect(last(panels)?.elements["wait-2-after"]).toMatchObject({ text: "Starts after #1" });
	});

	it("hu125_start_next_moves_it_to_the_front", async () => {
		const { panels, runs } = setup({ todosAtOnce: 1 });

		for (const id of [1, 2, 3]) await runs.owned(id);

		await runs.answered(3, { choice: "Start next" });

		expect(rowsOf(last(panels)).map((row) => row.title.slice(0, 2))).toEqual(["#1", "#3", "#2"]);
		expect(rowsOf(last(panels)).map((row) => row.chip)).toEqual(["Agent", "next", "2nd in line"]);
	});
});
