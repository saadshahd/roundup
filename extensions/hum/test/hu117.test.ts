import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import type { Element } from "../../../packages/contracts/generated/extension/Element";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { createRuns, type Host, type StepSpawn } from "../src/run.ts";
import type { Saved } from "../src/saved.ts";
import type { z } from "zod";
import { Kind } from "../src/schema.ts";

const docs = JSON.parse(readFileSync(new URL("../defaults/kinds/docs.json", import.meta.url), "utf8"));

type Chart = Extract<Element, { kind: "statechart" }>;

const world = (source: z.input<typeof Kind> = docs, owner: number[] = [], kept = new Map<number, Saved>()) => {
	const spawns: StepSpawn[] = [];
	const panels: Panel[] = [];
	const atSpawn: (Saved | undefined)[] = [];
	const kind = Kind.parse(source);

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body: "Kind: docs", refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 2, runCap: 99 }),
		spawn: async (params) => {
			atSpawn.push(structuredClone(kept.get(params.todo)));
			spawns.push(params);

			return { id: `agent-${spawns.length}` };
		},
		ask: async () => undefined,
		send: async () => undefined,
		show: async (panel) => void panels.push(panel),
		complete: async () => undefined,
		handToUser: async () => undefined,
		openPr: async () => ({ number: 1 }),
		armAutoMerge: async () => undefined,
		has: async () => true,
		owned: async () => owner,
		load: async (id) => kept.get(id),
		save: async (id, record) => void (record === undefined ? kept.delete(id) : kept.set(id, JSON.parse(JSON.stringify(record)))),
		landed: async () => [...kept.entries()].flatMap(([id, saved]) => (saved.landed === true ? [id] : [])),
	};

	const charts = (): Chart[] => Object.values(panels.at(-1)?.elements ?? {}).flatMap((element) => (element.kind === "statechart" ? [element] : []));

	return { kept, kind, spawns, panels, atSpawn, charts, runs: createRuns(host, { kinds: { docs: kind }, roles: {} }) };
};

const stateOf = (chart: Chart | undefined, id: string) => chart?.states.find((state) => state.id === id);

const taken = (chart: Chart | undefined) => chart?.arrows.filter((arrow) => arrow.taken).map((arrow) => `${arrow.from}>${arrow.to}`);

const looping = () => {
	const loop = structuredClone(docs);

	loop.machine.states.building.invoke.onDone = { target: "fixing" };
	loop.machine.states.fixing.invoke.onDone = { target: "fixing" };

	return loop;
};

const landing = () => {
	const done = structuredClone(docs);

	done.machine.states.building.invoke.onDone = { target: "done" };

	return done;
};

describe("HU117", () => {
	it("hu117_every_state_change_records_its_visit_and_arrow", async () => {
		const { kept, runs } = world();

		await runs.owned(106);

		expect(kept.get(106)?.run?.visits).toEqual({ queued: 1, building: 1 });
		expect(kept.get(106)?.run?.taken).toEqual([["queued", "building"]]);

		await runs.ended("agent-1", "done");

		expect(kept.get(106)?.run?.visits).toEqual({ queued: 1, building: 1, checking: 1 });
		expect(kept.get(106)?.run?.taken).toEqual([["queued", "building"], ["building", "checking"]]);
	});

	it("hu117_the_path_is_saved_before_hum_acts", async () => {
		const { atSpawn, runs } = world(looping());

		await runs.owned(106);
		await runs.ended("agent-1", "done");

		expect(atSpawn.map((saved) => saved?.run?.visits?.fixing)).toEqual([undefined, 1]);
	});

	it("hu117_a_loop_counts_each_entry", async () => {
		const { kept, runs } = world(looping());

		await runs.owned(106);
		await runs.ended("agent-1", "done");
		await runs.ended("agent-2", "done");

		expect(kept.get(106)?.run?.visits).toMatchObject({ fixing: 2 });
		expect(kept.get(106)?.run?.taken).toEqual([["queued", "building"], ["building", "fixing"], ["fixing", "fixing"]]);
	});

	it("hu117_a_landed_todo_keeps_its_path", async () => {
		const { kept, runs } = world(landing());

		await runs.owned(106);
		await runs.ended("agent-1", "done");

		expect(kept.get(106)).toMatchObject({ landed: true, run: { visits: { queued: 1, building: 1, done: 1 }, taken: [["queued", "building"], ["building", "done"]] } });
	});

	it("hu117_a_run_with_no_path_lights_only_its_current_state", async () => {
		const first = world();

		await first.runs.owned(106);

		const older = structuredClone(first.kept.get(106));

		if (older?.run === undefined) throw new Error("the run was not saved");

		delete older.run.visits;
		delete older.run.taken;

		const { charts, runs } = world(docs, [106], new Map([[106, older]]));

		await runs.restore();

		const [chart] = charts();

		expect(chart?.current).toBe("building");
		expect(chart?.states.filter((state) => state.visits > 0)).toEqual([]);
		expect(taken(chart)).toEqual([]);
	});

	it("hu117_the_chart_holds_the_loaded_kind_and_the_record", async () => {
		const { charts, runs } = world();

		await runs.owned(106);
		await runs.ended("agent-1", "done");

		const [chart] = charts();

		expect(chart?.states.map((state) => state.id)).toEqual(["queued", "building", "checking", "fixing", "merging", "done"]);
		expect(chart?.states.map((state) => state.visits)).toEqual([1, 1, 1, 0, 0, 0]);
		expect(chart?.arrows).toContainEqual({ from: "queued", to: "building", taken: true });
		expect(chart?.arrows).toContainEqual({ from: "checking", to: "fixing", taken: false });
		expect(taken(chart)).toEqual(["queued>building", "building>checking"]);
	});

	it("hu117_no_step_track_is_sent", async () => {
		const { panels, runs } = world();

		await runs.owned(106);

		expect(Object.values(panels.at(-1)?.elements ?? {}).some((element) => element.kind === "step-track")).toBe(false);
	});

	it("hu117_current_and_tone_follow_the_run", async () => {
		const running = world();

		await running.runs.owned(106);

		expect(running.charts()[0]).toMatchObject({ current: "building", tone: "accent" });

		const stuck = world();

		await stuck.runs.owned(106);
		await stuck.runs.ended("agent-1", "error");

		expect(stuck.charts()[0]).toMatchObject({ current: "stuck", tone: "red" });

		const back = structuredClone(docs);

		back.machine.states.building.invoke.onDone = { target: "fixing" };
		back.machine.states.fixing.invoke.onDone = { target: "building" };

		const capped = world(back);

		await capped.runs.owned(106);

		for (let agent = 1; agent <= 7; agent += 1) await capped.runs.ended(`agent-${agent}`, "done");

		expect(capped.charts()[0]).toMatchObject({ current: "fixing", tone: "red" });
	});

	it("hu117_a_landed_todo_has_no_current_state", async () => {
		const { charts, runs } = world(landing());

		await runs.owned(106);
		await runs.ended("agent-1", "done");

		const [chart] = charts();

		expect(chart?.current).toBeUndefined();
		expect(chart?.tone).toBeUndefined();
		expect(stateOf(chart, "done")?.visits).toBe(1);
	});

	it("hu117_an_exit_is_sent_only_once_entered", async () => {
		const { charts, runs } = world();

		await runs.owned(106);

		const before = charts()[0];

		expect(before?.states.map((state) => state.id)).not.toContain("stuck");
		expect(before?.states.map((state) => state.id)).not.toContain("asking");
		expect(before?.arrows.some((arrow) => arrow.to === "stuck" || arrow.to === "asking" || arrow.from === "asking")).toBe(false);

		await runs.ended("agent-1", "error");

		const after = charts()[0];

		expect(after?.states.map((state) => state.id)).toContain("stuck");
		expect(after?.arrows).toContainEqual({ from: "building", to: "stuck", taken: true });
		expect(after?.states.map((state) => state.id)).not.toContain("asking");
	});

	it("hu117_exits_come_from_tags_and_events_not_names", async () => {
		const renamed = JSON.parse(JSON.stringify(docs).replaceAll('"stuck":', '"dead":').replaceAll('"target":"stuck"', '"target":"dead"').replaceAll('"asking":', '"halt":').replaceAll('"target":"asking"', '"target":"halt"'));
		const { charts, runs } = world(renamed);

		await runs.owned(106);

		const ids = charts()[0]?.states.map((state) => state.id);

		expect(ids).not.toContain("dead");
		expect(ids).not.toContain("halt");
		expect(ids).toContain("fixing");
	});

	it("hu117_a_reached_state_with_an_agent_opens_it", async () => {
		const { charts, runs } = world();

		await runs.owned(106);
		await runs.ended("agent-1", "done");

		const [chart] = charts();

		expect(stateOf(chart, "building")?.open).toEqual({ agent: "agent-1" });
		expect(stateOf(chart, "checking")?.open).toBeUndefined();
		expect(stateOf(chart, "fixing")?.open).toBeUndefined();
		expect(stateOf(chart, "queued")?.open).toBeUndefined();
	});

	it("hu117_the_latest_agent_of_a_repeated_state_opens", async () => {
		const { charts, runs } = world(looping());

		await runs.owned(106);
		await runs.ended("agent-1", "done");
		await runs.ended("agent-2", "done");

		expect(stateOf(charts()[0], "fixing")?.open).toEqual({ agent: "agent-3" });
	});

	it("hu117_a_state_the_kind_dropped_is_left_out", async () => {
		const first = world();

		await first.runs.owned(106);
		await first.runs.ended("agent-1", "done");

		const dropped = structuredClone(docs);

		delete dropped.machine.states.checking;
		dropped.machine.states.building.invoke.onDone = { target: "merging" };

		const { charts, runs } = world(dropped, [106], first.kept);

		await runs.restore();

		const [chart] = charts();

		expect(chart?.states.map((state) => state.id)).not.toContain("checking");
		expect(chart?.arrows.some((arrow) => arrow.from === "checking" || arrow.to === "checking")).toBe(false);
		expect(chart?.current).toBeUndefined();
	});

	it("hu117_a_kind_edit_shows_on_the_next_panel", async () => {
		const { charts, kind, runs } = world();

		await runs.owned(106);

		expect(charts()[0]?.states.map((state) => state.id)).toContain("merging");

		delete kind.machine.states.merging;
		await runs.owned(107);

		expect(charts()[0]?.states.map((state) => state.id)).not.toContain("merging");
	});
});
