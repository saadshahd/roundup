import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { createRuns, type Host, type StepSpawn } from "../src/run.ts";
import type { Saved } from "../src/saved.ts";
import { Kind } from "../src/schema.ts";
import { report } from "./report.ts";

const docs = JSON.parse(readFileSync(new URL("../defaults/kinds/docs.json", import.meta.url), "utf8"));

const through = (to: string) => {
	const kind = structuredClone(docs);

	kind.machine.states.building.invoke.onDone = { target: to };
	kind.machine.states.fixing.invoke.onDone = { target: "fixing" };

	return Kind.parse(kind);
};

type Outside = { gone: number[]; found: string | undefined; unlanded: string[] };

const world = (target: string, body = "Kind: docs") => {
	const spawns: StepSpawn[] = [];
	const stopped: string[] = [];
	const hidden: string[] = [];
	const asked: string[] = [];
	const looked: [string, string][] = [];
	const kept = new Map<number, Saved>();
	const panels: Panel[] = [];
	const state: Outside = { gone: [], found: undefined, unlanded: [] };

	const host: Host = {
		todo: async (id) => ({ id, title: id === 1512 ? "Fix login" : `Todo ${id}`, body, refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 2, runCap: 99 }),
		spawn: async (params) => (spawns.push(params), { id: `agent-${spawns.length}` }),
		stop: async (agent) => void stopped.push(agent),
		hideAll: async (group) => void hidden.push(group),
		gone: async (ids) => ids.filter((id) => state.gone.includes(id)),
		started: async (group, name) => (looked.push([group, name]), state.found),
		ask: async ({ text }) => void asked.push(text),
		send: async () => undefined,
		show: async (panel) => void panels.push(panel),
		complete: async () => undefined,
		handToUser: async () => undefined,
		openPr: async () => ({ number: 1 }),
		armAutoMerge: async () => undefined,
		has: async () => true,
		unlanded: async () => state.unlanded,
		owned: async () => [1512],
		load: async (id) => kept.get(id),
		save: async (id, record) => void (record === undefined ? kept.delete(id) : kept.set(id, JSON.parse(JSON.stringify(record)))),
	};

	return { spawns, stopped, hidden, asked, looked, kept, panels, state, runs: () => createRuns(host, { kinds: { docs: through(target) }, roles: {} }) };
};

describe("HU152", () => {
	it("hu152_every_started_agent_carries_its_todos_group", async () => {
		const w = world("fixing");
		const runs = w.runs();

		await runs.owned(1512);
		await report(runs, "agent-1");

		expect(w.spawns).toHaveLength(2);
		expect(w.spawns.map((spawn) => spawn.group)).toEqual([{ key: "1512", name: "#1512 Fix login" }, { key: "1512", name: "#1512 Fix login" }]);
	});

	it("hu152_the_agent_is_named_by_number_and_step", async () => {
		const w = world("fixing");
		const runs = w.runs();

		await runs.owned(1512);
		await report(runs, "agent-1");

		expect(w.spawns.map((spawn) => spawn.name)).toEqual(["#1512 Build", "#1512 Fix"]);
	});

	it("hu152_a_crash_adopts_the_newest_unknown_agent_of_the_step", async () => {
		const w = world("fixing");

		w.kept.set(1512, { run: { kind: "docs", state: "building", talks: true, log: ["run"], fixRuns: [], last: "agent-1", agents: { building: "agent-1" } } });
		w.state.found = "agent-2";

		await w.runs().restore();

		expect(w.looked).toEqual([["1512", "#1512 Build"]]);
		expect(w.spawns).toHaveLength(0);
		expect(w.kept.get(1512)?.run).toMatchObject({ agent: "agent-2", last: "agent-2", agents: { building: "agent-2" } });

		const known = world("fixing");

		known.kept.set(1512, { run: { kind: "docs", state: "building", talks: true, log: ["run"], fixRuns: [], last: "agent-1", agents: { building: "agent-1" } } });
		known.state.found = "agent-1";

		await known.runs().restore();

		expect(known.spawns).toHaveLength(1);
	});

	it("hu152_a_finished_step_agent_stays_in_the_group", async () => {
		const w = world("fixing");
		const runs = w.runs();

		await runs.owned(1512);
		await report(runs, "agent-1");

		expect(w.stopped).toEqual(["agent-1"]);
		expect(w.hidden).toEqual([]);
	});

	it("hu152_an_ended_todo_hides_all_its_agents", async () => {
		const w = world("done");
		const runs = w.runs();

		await runs.owned(1512);
		await report(runs, "agent-1");

		expect(w.hidden).toEqual(["1512"]);

		const halted = world("fixing");
		const other = halted.runs();

		await other.owned(1512);
		await other.halted(1512);

		expect(halted.hidden).toEqual(["1512"]);
	});

	it("hu152_the_tick_finds_a_todo_completed_or_deleted_elsewhere", async () => {
		const w = world("fixing");
		const runs = w.runs();

		await runs.owned(1512);
		await runs.sweep();

		expect(w.hidden).toEqual([]);

		w.state.gone = [1512];
		await runs.sweep();

		expect(w.hidden).toEqual(["1512"]);
	});

	it("hu152_an_open_question_is_not_leaving", async () => {
		const w = world("fixing", "no kind named here");
		const runs = w.runs();

		await runs.owned(1512);

		expect(w.asked).toHaveLength(1);

		w.state.gone = [1512];
		await runs.sweep();
		await runs.dropped(1512);

		expect(w.hidden).toEqual([]);
	});

	it("hu152_unlanded_files_show_in_the_detail", async () => {
		const w = world("done");
		const runs = w.runs();

		w.state.unlanded = ["docs/a.md", "docs/b.md"];
		await runs.owned(1512);
		await report(runs, "agent-1");

		const note = w.panels.at(-1)?.elements["wait-1512-unlanded"];

		expect(note?.kind === "sentence" ? note.parts.map((part) => part.text).join("") : undefined).toBe("The worktree holds unlanded changes: docs/a.md docs/b.md");
	});
});
