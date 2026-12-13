import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { createRuns, type Host } from "../src/run.ts";
import type { Saved } from "../src/saved.ts";
import { Kind } from "../src/schema.ts";
import { linesOf, rowsOf } from "./panel.ts";

const docs = JSON.parse(readFileSync(new URL("../defaults/kinds/docs.json", import.meta.url), "utf8"));

const kind = structuredClone(docs);

kind.machine.states.building.invoke.onDone = { target: "done" };

const library = { kinds: { docs: Kind.parse(kind) }, roles: {} };

const textsOf = (panel: Panel | undefined) => Object.values(panel?.elements ?? {}).flatMap((element) => (element.kind === "heading" || element.kind === "text" ? [element.text] : []));


/** roundup's record: the Todos hum owns, which are done, and the store. */
const world = (ids: number[]) => {
	const done = new Set<number>();
	const store = new Map<number, Saved | undefined>();
	const panels: Panel[] = [];
	let n = 0;

	const boot = () => {
		const host: Host = {
			todo: async (id) => ({ id, title: `Todo ${id}`, body: "Kind: docs", refs: [], blocked: false, blockers: [] }),
			pad: async () => "",
			comments: async () => [],
			settings: async () => ({ todosAtOnce: 9, runCap: 99 }),
			spawn: async () => ({ id: `agent-${++n}` }),
			ask: async () => undefined,
			send: async () => undefined,
			show: async (panel) => void panels.push(panel),
			complete: async (id) => void done.add(id),
			handToUser: async () => undefined,
			openPr: async () => ({ number: 1 }),
			armAutoMerge: async () => undefined,
			has: async () => true,
			base: async () => "main",
			land: async () => ({ merged: true }),
			owned: async () => ids.filter((id) => !done.has(id)),
			landed: async () => ids.filter((id) => done.has(id) && store.get(id)?.landed === true),
			load: async (id) => store.get(id),
			save: async (id, record) => void store.set(id, record),
		};

		return createRuns(host, library);
	};

	return { boot, done, panels };
};

describe("HU92", () => {
	it("hu92_a_restart_keeps_landed_rows_and_the_head_count", async () => {
		const { boot, panels } = world([1, 2, 3, 4, 5, 6, 7, 8]);
		const first = boot();

		for (let id = 1; id <= 8; id++) await first.owned(id);

		for (let n = 1; n <= 5; n++) await first.ended(`agent-${n}`, "done");

		await boot().restore();

		const rows = rowsOf(panels.at(-1));

		expect(rows).toHaveLength(8);
		expect(rows.filter((row) => row.chip === "landed")).toHaveLength(5);
		expect(linesOf(panels.at(-1)).some((line) => line.includes("5 landed"))).toBe(true);
	});

	it("hu92_a_second_restart_shows_the_same_landed_rows", async () => {
		const { boot, panels } = world([1, 2, 3, 4, 5, 6, 7, 8]);
		const first = boot();

		for (let id = 1; id <= 8; id++) await first.owned(id);

		for (let n = 1; n <= 5; n++) await first.ended(`agent-${n}`, "done");

		await boot().restore();
		await boot().restore();

		expect(rowsOf(panels.at(-1)).filter((row) => row.chip === "landed")).toHaveLength(5);
		expect(linesOf(panels.at(-1)).some((line) => line.includes("5 landed"))).toBe(true);
	});

	it("hu92_a_todo_hum_did_not_land_gets_no_row", async () => {
		const { boot, done, panels } = world([1, 2]);
		const first = boot();

		await first.owned(1);
		await first.ended("agent-1", "done");
		done.add(2);

		await boot().restore();

		expect(rowsOf(panels.at(-1)).map((row) => row.title)).toEqual(["#1 Todo 1"]);
	});
});
