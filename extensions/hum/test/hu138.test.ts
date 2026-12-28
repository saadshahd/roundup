import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { createRuns, type Host, type StepSpawn } from "../src/run.ts";
import { Kind } from "../src/schema.ts";
import { report } from "./report.ts";

const read = (file: string) => readFileSync(new URL(`../${file}`, import.meta.url), "utf8");

const kinds = Object.fromEntries(["docs", "feature", "fix"].map((name) => [name, Kind.parse(JSON.parse(read(`defaults/kinds/${name}.json`)))]));

const CLEAR = "Kind: feature\n\n## Outcome\nA hum row says why it waits.\n\n## Done when\nThe row's chip names the cause.";

const world = (body: string) => {
	const spawns: StepSpawn[] = [];
	const asked: string[] = [];
	const calls: string[] = [];

	const host: Host = {
		todo: async (id) => ({ id, title: "Fix the docs", body, refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 1, runCap: 99 }),
		spawn: async (params) => (spawns.push(params), { id: `agent-${spawns.length}` }),
		ask: async ({ text }) => void asked.push(text),
		send: async () => undefined,
		has: async () => true,
		complete: async (id) => void calls.push(`complete ${id}`),
		handToUser: async () => undefined,
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => {},
		commit: async (branch) => void calls.push(`commit ${branch}`),
		land: async (agent) => (calls.push(`land ${agent}`), { merged: true }),
		checkCommand: async () => "true",
		runCheck: async () => ({ ok: true, out: "" }),
		base: async () => "main",
		requiresPr: async () => false,
		push: async () => undefined,
		patchId: async () => "p",
	};

	const roles = { build: "BUILD", repro: "REPRO", plan: "PLAN", ideate: "IDEATE", "shape": "SHAPE" };

	return { spawns, asked, calls, runs: createRuns(host, { kinds, roles }) };
};

describe("HU138", () => {
	it("hu138_every_step_prompt_carries_its_report_command", async () => {
		for (const body of ["Kind: docs", "Kind: fix", CLEAR]) {
			const { runs, spawns } = world(body);

			await runs.owned(1);

			expect(spawns[0]?.prompt).toContain("rup hum step-ended --event");
		}
	});

	it("hu138_an_ondone_step_names_only_done", async () => {
		const { runs, spawns } = world("Kind: docs");

		await runs.owned(1);

		const prompt = spawns[0]?.prompt ?? "";

		expect(prompt.match(/step-ended --event [\w-]+/g)).toEqual(["step-ended --event done"]);
		expect(prompt).not.toContain("the repro is written");
	});

	it("hu138_the_role_texts_say_to_report", () => {
		for (const role of ["build", "fix"]) {
			expect(read(`defaults/roles/${role}.md`)).toContain("report the step with `rup hum step-ended`");
			expect(read(`defaults/roles/${role}.md`)).not.toContain("end your turn");
		}
	});

	it("hu138_a_report_commits_then_moves_the_todo_on", async () => {
		const { runs, calls } = world("Kind: docs");

		await runs.owned(1);
		await report(runs, "agent-1");

		expect(calls).toEqual(["commit hum/1", "land agent-1", "complete 1"]);
	});

	it("hu138_an_idle_turn_commits_and_moves_nothing", async () => {
		const { runs, calls, spawns } = world("Kind: docs");

		await runs.owned(1);
		await runs.idle("agent-1");

		expect(calls).toEqual([]);
		expect(spawns).toHaveLength(1);
	});

	it("hu138_a_second_report_changes_nothing", async () => {
		const { runs, calls } = world("Kind: docs");

		await runs.owned(1);
		await report(runs, "agent-1");

		expect(await report(runs, "agent-1")).toHaveProperty("deny");
		expect(calls).toEqual(["commit hum/1", "land agent-1", "complete 1"]);
	});

	it("hu138_a_talk_step_still_ends_on_agreed", async () => {
		const { runs, spawns, asked } = world("Kind: feature");

		await runs.owned(1);
		await runs.idle("agent-1");

		expect(asked).toEqual([]);
		expect(await report(runs, "agent-1")).toHaveProperty("deny");

		await report(runs, "agent-1", "agreed");

		expect(spawns).toHaveLength(2);
	});
});

describe("HU217", () => {
	it("hu217_a_report_through_the_tool_needs_no_agent_id", () => {
		const manifest: { commands: { name: string; args: { key: string; required?: boolean }[] }[] } = JSON.parse(read("rup-extension.json"));
		const args = manifest.commands.find((command) => command.name === "step-ended")?.args ?? [];

		expect(args.find((arg) => arg.key === "agent")?.required).not.toBe(true);
		expect(args.find((arg) => arg.key === "event")?.required).toBe(true);
	});

	it("hu217_a_step_prompt_names_the_tool_then_the_rup_command", async () => {
		const { runs, spawns } = world("Kind: docs");

		await runs.owned(1);

		const prompt = spawns[0]?.prompt ?? "";

		expect(prompt).toContain("`extension_run`");
		expect(prompt.indexOf("extension_run")).toBeLessThan(prompt.indexOf("rup hum step-ended --event"));
	});
});
