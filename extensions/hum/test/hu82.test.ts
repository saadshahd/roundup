import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { createRuns, type Host, type Library, type StepSpawn } from "../src/run.ts";
import { Kind } from "../src/schema.ts";

const read = (file: string) => readFileSync(new URL(`../${file}`, import.meta.url), "utf8");

const library: Library = { kinds: { fix: Kind.parse(JSON.parse(read("defaults/kinds/fix.json"))) }, roles: { repro: read("defaults/roles/repro.md") } };

const nameFor = async (id: number, title: string): Promise<StepSpawn | undefined> => {
	const spawns: StepSpawn[] = [];

	const host: Host = {
		todo: async () => ({ id, title, body: "Kind: fix", refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 2, runCap: 8 }),
		spawn: async (params) => {
			spawns.push(params);

			return { id: "agent-1" };
		},
		ask: async () => undefined,
		send: async () => undefined,
		has: async () => true,
		complete: async () => undefined,
		handToUser: async () => undefined,
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => {},
	};

	await createRuns(host, library).owned(id);

	return spawns[0];
};

describe("HU82", () => {
	it("hu82_a_step_agents_name_holds_the_todo_number", async () => {
		expect((await nameFor(243, "Fix the refresh race"))?.group?.name).toBe("#243 Fix the refresh race");

		const cut = (await nameFor(243, "A very long title that runs well past the width of a Rail row"))?.group?.name;

		expect(cut).toHaveLength(42);
		expect(cut?.startsWith("#243 A very long")).toBe(true);
	});

	it("hu82_the_prompt_says_hum_commits_the_change", () => {
		for (const role of ["build", "fix"]) {
			expect(read(`defaults/roles/${role}.md`)).toContain("hum commits the change. Ask the user nothing about committing: report the step with `rup hum step-ended` once the change is in the working tree.");
		}
	});
});
