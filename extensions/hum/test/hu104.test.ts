import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { createRuns, type Host, type StepSpawn } from "../src/run.ts";
import { Kind } from "../src/schema.ts";
import { report } from "./report.ts";

const docs = JSON.parse(readFileSync(new URL("../defaults/kinds/docs.json", import.meta.url), "utf8"));

docs.machine.states.building.invoke.onDone = { target: "fixing" };

docs.machine.states.fixing.invoke.onDone = { target: "fixing" };

const setup = () => {
	const spawns: StepSpawn[] = [];
	const hidden: string[] = [];
	const panels: Panel[] = [];
	let n = 0;

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body: "Kind: docs", refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 2, runCap: 99 }),
		spawn: async (params) => (spawns.push(params), { id: `agent-${++n}` }),
		hide: async (agent) => void hidden.push(agent),
		ask: async () => undefined,
		send: async () => undefined,
		show: async (panel) => void panels.push(panel),
		complete: async () => undefined,
		handToUser: async () => undefined,
		openPr: async () => ({ number: 1 }),
		armAutoMerge: async () => undefined,
		has: async () => true,
	};

	return { spawns, hidden, panels, runs: createRuns(host, { kinds: { docs: Kind.parse(docs) }, roles: {} }) };
};

const tracks = (panel: Panel | undefined) => Object.values(panel?.elements ?? {}).flatMap((element) => (element.kind === "step-track" ? [element] : []));

describe("HU104", () => {
	it("hu104_a_state_change_adds_no_rail_row", async () => {
		const { spawns, runs } = setup();

		await runs.owned(106);
		await report(runs, "agent-1");

		expect(spawns.length).toBeGreaterThan(1);
		expect(new Set(spawns.map((spawn) => spawn.name))).toEqual(new Set(["#106 Todo 106"]));
	});

	it("hu104_the_row_follows_the_current_step_agent", async () => {
		const { hidden, runs } = setup();

		await runs.owned(106);
		await report(runs, "agent-1");

		expect(hidden).toEqual(["agent-1"]);
	});
});

describe("HU104 unlanded changes", () => {
	it("hu104_a_completed_todo_names_unlanded_worktree_files", async () => {
		const done = structuredClone(docs);

		done.machine.states.building.invoke.onDone = { target: "done" };

		const panels: Panel[] = [];
		let n = 0;

		const runs = createRuns(
			{
				todo: async (id) => ({ id, title: `Todo ${id}`, body: "Kind: docs", refs: [] }),
				pad: async () => "",
				comments: async () => [],
				settings: async () => ({ todosAtOnce: 2, runCap: 99 }),
				spawn: async () => ({ id: `agent-${++n}` }),
				ask: async () => undefined,
				send: async () => undefined,
				show: async (panel) => void panels.push(panel),
				complete: async () => undefined,
				handToUser: async () => undefined,
				openPr: async () => ({ number: 1 }),
				armAutoMerge: async () => undefined,
				has: async () => true,
				unlanded: async (branch) => (branch === "hum/106" ? ["docs/a.md", "docs/b.md"] : []),
			},
			{ kinds: { docs: Kind.parse(done) }, roles: {} },
		);

		await runs.owned(106);
		await report(runs, "agent-1");

		const note = panels.at(-1)?.elements["wait-106-unlanded"];

		expect(note?.kind === "sentence" ? note.parts.map((part) => part.text).join("") : undefined).toBe("The worktree holds unlanded changes: docs/a.md docs/b.md");
	});
});

describe("HU105", () => {
	it("hu105_a_click_on_a_reached_state_opens_that_steps_agent", async () => {
		const { panels, runs } = setup();

		await runs.owned(106);
		await report(runs, "agent-1");

		const [track] = tracks(panels.at(-1));

		expect(track?.actions?.[2]?.open?.agent).toBe("agent-1");
		expect(track?.actions?.[3]?.open?.agent).toBe("agent-2");
	});
});
