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

describe("HU124", () => {
	it("hu124_a_waiting_talk_heads_the_list", async () => {
		const { panels, runs } = setup({ talks: true });

		await runs.owned(1);
		await runs.owned(2);
		await report(runs, "agent-2");

		const rows = rootOf(last(panels)).filter((id) => id.startsWith("wait-"));

		expect(rows[0]).toBe("wait-2");
		expect(last(panels)?.elements["wait-2"]).toMatchObject({ kind: "wait-row", tone: "waiting" });
	});

	it("hu124_stuck_comes_before_your_turn", async () => {
		const { panels, runs } = setup({ talks: true });

		await runs.owned(1);
		await runs.owned(2);
		await report(runs, "agent-2");
		await runs.ended("agent-1", "error");

		expect(rootOf(last(panels)).filter((id) => id.startsWith("wait-")).slice(0, 2)).toEqual(["wait-1", "wait-2"]);
	});

	it("hu124_a_waiting_talk_frees_its_place_and_the_next_starts", async () => {
		const { spawned, runs } = setup({ talks: true, todosAtOnce: 1 });

		await runs.owned(1);
		await runs.owned(2);

		expect(spawned).toEqual([1]);

		await report(runs, "agent-1");

		expect(spawned).toEqual([1, 2]);
	});

	it("hu124_an_agreed_talk_waits_for_a_free_place", async () => {
		const { panels, spawned, runs } = setup({ talks: true, todosAtOnce: 1 });

		await runs.owned(1);
		await runs.owned(2);
		await report(runs, "agent-1");
		await runs.answered(1, { text: "go" });

		expect(spawned).toEqual([1, 2]);
		expect(rowsOf(last(panels)).find((row) => row.title.startsWith("#1"))?.chip).toBe("next");

		await report(runs, "agent-2");
		await runs.answered(2, { text: "go" });

		expect(spawned).toEqual([1, 2, 1]);
	});

	it("hu124_no_todo_is_ever_silent", async () => {
		const { panels, runs } = setup({ talks: true, todosAtOnce: 1 });

		for (const id of [1, 2, 3]) await runs.owned(id);

		await report(runs, "agent-1");

		const chips = rowsOf(last(panels)).map((row) => row.chip);

		expect(chips).toHaveLength(3);
		expect(chips.every((chip) => chip !== undefined && chip !== "")).toBe(true);
	});
});
