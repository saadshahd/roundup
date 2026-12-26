import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { createRuns, type CiStart, type Host, type Library, type StepSpawn } from "../src/run.ts";
import { Kind } from "../src/schema.ts";
import { report } from "./report.ts";

const read = (file: string) => readFileSync(new URL(`../${file}`, import.meta.url), "utf8");

const library: Library = { kinds: { fix: Kind.parse(JSON.parse(read("defaults/kinds/fix.json"))) }, roles: { build: "BUILD", checks: "CHECKS", "bug-gone": "PROVE", review: "REVIEW" } };

const fakeHost = (over: Partial<Host> = {}) => {
	const spawns: StepSpawn[] = [];
	const starts: CiStart[] = [];
	const sent: { agent: string; body: string }[] = [];

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body: "Kind: fix", refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 2, runCap: 8, runsOn: "GitHub CI" }),
		spawn: async (params) => {
			spawns.push(params);

			return { id: `agent-${spawns.length}` };
		},
		ask: async () => undefined,
		send: async (agent, body) => void sent.push({ agent, body }),
		has: async () => true,
		complete: async () => undefined,
		handToUser: async () => undefined,
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => undefined,
		startCi: async (params) => {
			starts.push(params);

			return { refused: false };
		},
		...over,
	};

	return { host, spawns, starts, sent };
};

describe("HU25", () => {
	it("hu25_owned_dispatches_through_the_github_channel", async () => {
		const { host, spawns, starts } = fakeHost();

		await createRuns(host, library).owned(7);

		expect(starts).toEqual([{ todo: 7, step: "reproducing", branch: "hum/7" }]);
		expect(spawns).toEqual([]);

		const refused = fakeHost({ startCi: async () => ({ refused: true }) });

		await createRuns(refused.host, library).owned(7);

		expect(refused.spawns).toHaveLength(1);
	});

	it("hu25_the_runner_runs_steps_until_one_needs_the_user", async () => {
		const { host, spawns, starts } = fakeHost({ checkCommand: async () => "t", runCheck: async () => ({ ok: true, out: "" }) });
		const runs = createRuns(host, library);

		await runs.step({ todo: 3, step: "building", branch: "hum/7" });

		await report(runs, "agent-1");

		expect(spawns.map((s) => s.prompt.split("\n")[0])).toEqual(["BUILD"]);
		expect(spawns.every((s) => s.worktree.branch === "hum/7")).toBe(true);
		expect(starts).toEqual([]);
	});

	it("hu25_the_answer_resumes_the_step_as_a_message", async () => {
		const { host, spawns, starts } = fakeHost();
		const runs = createRuns(host, library);

		await runs.owned(7);
		await runs.answered(7, { text: "use the second approach" });

		expect(starts).toEqual([
			{ todo: 7, step: "reproducing", branch: "hum/7" },
			{ todo: 7, step: "reproducing", branch: "hum/7", answer: "use the second approach" },
		]);
		expect(spawns).toEqual([]);

		const runner = fakeHost({ agents: async () => ["resumed"] });

		await createRuns(runner.host, library).step({ todo: 3, step: "reproducing", branch: "hum/7", answer: "use the second approach" });

		expect(runner.sent).toEqual([{ agent: "resumed", body: "use the second approach" }]);
		expect(runner.spawns).toEqual([]);
	});
});
