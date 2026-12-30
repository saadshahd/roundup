import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { createRuns, type Host, type Library } from "../src/run.ts";
import { Kind } from "../src/schema.ts";
import { panelOf } from "../src/panel.ts";
import { buttonsOf, fixture } from "./panel.ts";

const kind = Kind.parse(JSON.parse(readFileSync(new URL("../defaults/kinds/fix.json", import.meta.url), "utf8")));

const short = Kind.parse({ ...kind, machine: { id: "short", version: "1", initial: "working", states: { working: { invoke: { src: "work", onDone: { target: "done" }, onError: { target: "stuck" } } }, stuck: { tags: ["stuck"] }, done: { type: "final" } } } });

const library: Library = { kinds: { fix: short }, roles: {} };

const live = () => {
	const shown: Panel[] = [];
	const handed: number[] = [];
	const owned: number[] = [];
	const kept = new Map<number, unknown>();
	const removed: number[] = [];
	let holds: readonly number[] = [];

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body: "Kind: fix", refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 1, runCap: 8 }),
		spawn: async () => ({ id: "agent-1" }),
		ask: async () => undefined,
		send: async () => undefined,
		has: async () => false,
		complete: async () => undefined,
		handToUser: async (id) => void handed.push(id),
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => undefined,
		show: async (panel) => void shown.push(panel),
		remove: async (id) => void removed.push(id),
		save: async (id, record) => void kept.set(id, record),
		stopped: async () => holds,
		parts: { create: async () => 0, own: async (id) => void owned.push(id), block: async () => undefined, list: async () => new Map() },
	};

	return { runs: createRuns(host, library), shown, handed, owned, kept, removed, holds: (ids: readonly number[]) => void (holds = ids) };
};


const last = (shown: Panel[]): Panel | undefined => shown.at(-1);

const dropped = async () => {
	const t = live();

	await t.runs.owned(5);
	t.holds([5]);
	await t.runs.halted(5);

	return t;
};

describe("HU227", () => {
	it("hu227_a_cleared_row_stays_gone_after_restart", async () => {
		const t = await dropped();

		expect(t.kept.get(5)).toMatchObject({ stopped: true, endedAt: expect.any(Number) });
		expect(buttonsOf(last(t.shown), "wait-5").map((button) => button.label)).toContain("Clear");

		await t.runs.cleared(5);

		expect(t.kept.get(5)).toBeUndefined();
		expect(last(t.shown)?.elements["wait-5"]).toBeUndefined();
	});

	it("hu227_delete_todo_lives_inside_details_with_a_confirm", async () => {
		const t = await dropped();
		const panel = last(t.shown);
		const details = panel?.elements["wait-5-details"];

		expect(details?.kind === "details" ? details.children : []).toEqual(expect.arrayContaining(["wait-5-untouched", "wait-5-delete"]));
		expect(buttonsOf(panel, "wait-5").map((button) => button.label)).not.toContain("Delete Todo #5");

		await t.runs.deleteAsk(5);

		expect(t.removed).toEqual([]);
		expect(last(t.shown)?.elements["wait-5-delete-ask"]).toEqual({ kind: "text", text: "Delete Todo #5? Branch stays." });

		await t.runs.deleteCancel(5);

		expect(last(t.shown)?.elements["wait-5-delete-ask"]).toBeUndefined();
		expect(t.removed).toEqual([]);
	});

	it("hu227_deleting_a_todo_leaves_its_branch", async () => {
		const t = await dropped();

		await t.runs.deleteDo(5);

		expect(t.removed).toEqual([]);

		await t.runs.deleteAsk(5);
		await t.runs.deleteDo(5);

		expect(t.removed).toEqual([5]);
		expect(t.kept.get(5)).toBeUndefined();
		expect(last(t.shown)?.elements["wait-5"]).toBeUndefined();
	});

	it("hu227_ended_rows_carry_clear_and_ended_at", async () => {
		const t = await dropped();

		expect(t.kept.get(5)).toMatchObject({ endedAt: expect.any(Number) });
		expect(buttonsOf(last(t.shown), "wait-5").map((button) => button.label)).toEqual(["Give it back to hum", "Clear"]);
	});

	it("hu227_the_heading_is_singular_for_one", () => {
		const stuck = (todo: number) => fixture(todo, { turn: "stuck" });

		expect(panelOf([stuck(1)]).elements.head).toEqual({ kind: "heading", text: "1 needs you" });
		expect(panelOf([stuck(1), stuck(2)]).elements.head).toEqual({ kind: "heading", text: "2 need you" });
	});

	it("hu227_a_dropped_row_has_one_short_subline", async () => {
		const t = await dropped();
		const text = JSON.stringify(last(t.shown));

		expect(text).toContain("branch kept");
		expect(text).not.toContain("You dropped it");
	});
});
