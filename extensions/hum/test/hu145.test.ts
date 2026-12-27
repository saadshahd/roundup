import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import shipped from "../defaults/hum.json" with { type: "json" };
import { createRuns, type Host, type StepSpawn } from "../src/run.ts";
import { fakeDollar, hostIn } from "./dollar.ts";
import { HumConfig, Kind } from "../src/schema.ts";

const feature = JSON.parse(readFileSync(new URL("../defaults/kinds/feature.json", import.meta.url), "utf8"));

type Step = { engine?: string; model?: string };

type Project = { engine?: string; models?: { light: string; standard: string; top: string } };

const setup = (step: Step, project: Project = {}, refuse: string[] = []) => {
	const kind = structuredClone(feature);

	const stepState = Object.keys(kind.machine.states).find((name) => kind.machine.states[name].invoke !== undefined);

	Object.assign(kind.machine.states[stepState ?? kind.machine.initial], step);

	const library = { kinds: { feature: Kind.parse(kind) }, roles: {}, config: HumConfig.parse({ ...shipped, ...project }) };
	const spawns: StepSpawn[] = [];
	const asks: { text: string; choices: readonly string[] }[] = [];
	const comments: string[] = [];

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body: "Kind: feature", refs: [] }),
		pad: async () => "",
		comments: async () => comments.map((body) => ({ author: "hum", body })),
		settings: async () => ({ todosAtOnce: 1, runCap: 99 }),
		spawn: async (params) => {
			const why = refuse.shift();

			if (why !== undefined) throw new Error(why);

			spawns.push(params);

			return { id: `agent-${spawns.length}` };
		},
		ask: async ({ text, choices }) => void asks.push({ text, choices }),
		comment: async (_, body) => void comments.push(body),
		send: async () => undefined,
		has: async () => false,
		complete: async () => undefined,
		handToUser: async () => undefined,
		openPr: async () => ({ number: 1 }),
		armAutoMerge: async () => undefined,
	};

	return { runs: createRuns(host, library), spawns, asks, comments, library };
};

const first = async (step: Step, project?: Project) => {
	const t = setup(step, project);
	await t.runs.owned(1);

	return t.spawns[0];
};

const picked = (spawn: StepSpawn | undefined) => [spawn?.engine, spawn?.model];

describe("HU145", () => {
	it("hu145_a_step_with_engine_and_model_uses_both", async () => {
		expect(picked(await first({ engine: "agy", model: "gemini-4-neon-high" }, { engine: "claude-code" }))).toEqual(["agy", "gemini-4-neon-high"]);
	});

	it("hu145_a_step_with_only_a_model_takes_the_projects_engine", async () => {
		expect(picked(await first({ model: "opus" }, { engine: "agy" }))).toEqual(["agy", "opus"]);
	});

	it("hu145_a_step_with_only_an_engine_takes_the_tier_model", async () => {
		const models = { light: "h", standard: "mine", top: "t" };

		expect(picked(await first({ engine: "agy" }, { engine: "agy", models }))).toEqual(["agy", "mine"]);
		expect(picked(await first({ engine: "agy" }, { engine: "claude-code", models }))).toEqual(["agy", "sonnet"]);
	});

	it("hu145_a_step_naming_nothing_takes_the_projects_choice", async () => {
		const models = { light: "h", standard: "mine", top: "t" };

		expect(picked(await first({}, { engine: "agy", models }))).toEqual(["agy", "mine"]);
	});

	it("hu145_a_tier_name_is_passed_on_claude_code_and_on_agy", async () => {
		expect(picked(await first({}, { engine: "claude-code" }))).toEqual(["claude-code", "sonnet"]);
		expect(picked(await first({}, { engine: "agy" }))).toEqual(["agy", "sonnet"]);
	});

	it("hu145_no_engine_named_passes_none", async () => {
		expect(await first({})).not.toHaveProperty("engine");
	});

	it("hu145_a_tier_name_is_not_dropped_on_agy", async () => {
		expect((await first({ engine: "agy" }))?.model).toBe("sonnet");
	});

	it("hu145_every_step_starts_through_agents_spawn", async () => {
		const t = setup({});
		await t.runs.owned(1);

		expect(t.spawns).toHaveLength(1);
	});

	it("hu145_a_change_to_the_project_applies_to_the_next_step", async () => {
		const t = setup({});
		await t.runs.owned(1);
		Object.assign(t.library.config, { engine: "agy" });
		await t.runs.reported({ agent: "agent-1", event: "agreed" });

		expect(t.spawns.map((spawn) => spawn.engine)).toEqual([undefined, "agy"]);
	});
});

describe("HU103", () => {
	it("hu145_hum_reads_no_models_roles_hu103_hum_reads_no_models_roles", async () => {
		const roles = { models: { roles: { build: { engine: "agy", model: "gemini-4-neon-high" } } }, worktrees: { on: true, check: null } };
		const spawned: object[] = [];

		const $ = fakeDollar({
			project: { get: async () => roles },
			todos: { ...fakeDollar().todos, get: async (p) => ({ id: p.id, title: "Todo", body: "Kind: feature", refs: [] }) },
			agents: { ...fakeDollar().agents, spawn: async (p) => (spawned.push(p), { id: "agent-1" }) },
		});

		const host = { ...hostIn("/project", $), worktree: async () => undefined };
		await createRuns(host, { kinds: { feature: Kind.parse(feature) }, roles: {}, config: HumConfig.parse(shipped) }).owned(1);

		expect(spawned).toHaveLength(1);
		expect(spawned[0]).not.toMatchObject({ engine: "agy" });
		expect(spawned[0]).not.toHaveProperty("model", "gemini-4-neon-high");
	});
});

describe("HU146", () => {
	it("hu146_a_refused_spawn_asks_with_the_daemons_words", async () => {
		const t = setup({}, {}, ["engine agy has no model sonnet"]);
		await t.runs.owned(1);

		expect(t.spawns).toEqual([]);
		expect(t.asks[0]?.text).toContain("engine agy has no model sonnet");
		expect(t.asks[0]?.choices).toEqual(["Run again", "Stop"]);
	});

	it("hu146_run_again_reads_the_choice_afresh", async () => {
		const t = setup({}, {}, ["refused"]);
		await t.runs.owned(1);
		Object.assign(t.library.config, { engine: "agy" });
		await t.runs.answered(1, { choice: "Run again" });

		expect(picked(t.spawns[0])).toEqual(["agy", "sonnet"]);
	});

	it("hu146_a_refused_spawn_frees_the_place", async () => {
		const t = setup({}, {}, ["refused"]);
		await t.runs.owned(1);
		await t.runs.owned(2);

		expect(t.asks).toHaveLength(1);
		expect(t.spawns).toHaveLength(1);
	});

	it("hu146_another_engine_gets_no_tier_name_and_one_comment", async () => {
		const t = setup({}, { engine: "codex" });
		await t.runs.owned(1);
		await t.runs.reported({ agent: "agent-1", event: "agreed" });

		expect(t.spawns.map((spawn) => picked(spawn))).toEqual([["codex", undefined], ["codex", undefined]]);
		expect(t.comments).toHaveLength(1);
	});
});
