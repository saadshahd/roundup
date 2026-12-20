import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import shipped from "../defaults/hum.json" with { type: "json" };
import { createRuns, type Host, type Library, type StepSpawn } from "../src/run.ts";
import { HumConfig, Kind } from "../src/schema.ts";

const kindOf = (name: string) => Kind.parse(JSON.parse(readFileSync(new URL(`../defaults/kinds/${name}.json`, import.meta.url), "utf8")));

const config = HumConfig.parse({
	...shipped,
	paths: [
		{ glob: "ui/**", level: "low" },
		{ glob: "src/billing/**", level: "high" },
		{ glob: "src/**", level: "medium" },
		{ glob: "**/*.md", level: "low" },
	],
});

const library: Library = {
	kinds: { feature: kindOf("feature"), docs: kindOf("docs") },
	roles: {},
	config,
};

const setup = (kind: "feature" | "docs", changed: { paths: string[]; size?: number }) => {
	const spawns: StepSpawn[] = [];
	const calls: string[] = [];
	const asks: string[] = [];
	let at = 0;

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body: `Kind: ${kind}`, refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 1, runCap: 99 }),
		spawn: async (params) => {
			spawns.push(params);
			at += 1;

			return { id: `agent-${at}` };
		},
		ask: async ({ text }) => void asks.push(text),
		send: async () => undefined,
		has: async () => false,
		complete: async (id) => void calls.push(`complete ${id}`),
		handToUser: async () => undefined,
		openPr: async () => ({ number: 1 }),
		armAutoMerge: async () => undefined,
		checkCommand: async () => "check",
		runCheck: async () => ({ ok: true, out: "" }),
		changes: async () => ({ paths: changed.paths, size: changed.size ?? 10, loosened: false, pinChanged: false }),
		land: async (agent) => {
			calls.push(`land ${agent}`);

			return { merged: true };
		},
		base: async () => "main",
		requiresPr: async () => false,
		patchId: async () => "p",
	};

	return { runs: createRuns(host, library), spawns, calls, asks, agent: () => `agent-${at}` };
};

/** Drives a feature Todo to its checks: ideate, shape, plan, build. */
const toChecks = async (t: ReturnType<typeof setup>) => {
	await t.runs.owned(1);
	await t.runs.reported({ agent: t.agent(), event: "agreed" });
	await t.runs.reported({ agent: t.agent(), event: "agreed" });
	await t.runs.reported({ agent: t.agent(), event: "plan-ready" });
	await t.runs.ended(t.agent(), "done");
};

describe("HU67", () => {
	it("hu67_the_change_is_placed_at_a_level", async () => {
		const ui = setup("feature", { paths: ["ui/a.ts"] });
		await toChecks(ui);

		expect(ui.calls).toEqual(["land agent-4", "complete 1"]);

		const billing = setup("feature", { paths: ["src/billing/a.ts"] });
		await toChecks(billing);

		expect(billing.asks.at(-1)).toBe("Review the change");
	});

	it("hu67_the_level_decides_the_review", async () => {
		const none = setup("feature", { paths: ["ui/a.ts"] });
		await toChecks(none);

		expect(none.spawns).toHaveLength(4);
		expect(none.calls).toContain("land agent-4");

		const agent = setup("feature", { paths: ["src/a.ts"] });
		await toChecks(agent);

		expect(agent.spawns).toHaveLength(5);

		const owner = setup("feature", { paths: ["src/billing/a.ts"] });
		await toChecks(owner);

		expect(owner.spawns).toHaveLength(4);
		expect(owner.asks).toEqual(["Review the change"]);
	});

	it("hu67_each_step_runs_on_its_tier_model", async () => {
		const light = setup("feature", { paths: ["src/a.ts"] });
		await toChecks(light);

		expect(light.spawns.map((spawn) => spawn.model)).toEqual(["sonnet", "sonnet", "sonnet", "sonnet", "sonnet"]);

		const top = setup("feature", { paths: ["src/billing/a.ts"] });
		await toChecks(top);
		await top.runs.answered(1, { text: "change it" });

		expect(top.spawns.map((spawn) => spawn.model)).toEqual(["sonnet", "sonnet", "sonnet", "sonnet", "opus"]);
		expect(top.spawns.every((spawn) => !("effort" in spawn))).toBe(true);
	});

	it("hu67_a_docs_change_that_touches_code_moves_kind", async () => {
		const t = setup("docs", { paths: ["README.md", "src/a.ts"] });

		await t.runs.owned(1);
		await t.runs.ended(t.agent(), "done");

		expect(t.calls).toEqual([]);
		expect(t.spawns).toHaveLength(2);
		expect(t.spawns[1]?.worktree).toEqual(t.spawns[0]?.worktree);

		const prose = setup("docs", { paths: ["README.md"] });

		await prose.runs.owned(1);
		await prose.runs.ended(prose.agent(), "done");

		expect(prose.calls).toEqual(["land agent-1", "complete 1"]);
	});
});
