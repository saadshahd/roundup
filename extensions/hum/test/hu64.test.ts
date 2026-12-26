import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { type CheckRan, runCheck } from "../src/checks.ts";
import { createRuns, type Host, type Library, type StepSpawn } from "../src/run.ts";
import { Kind } from "../src/schema.ts";
import { report } from "./report.ts";

const feature = Kind.parse(JSON.parse(readFileSync(new URL("../defaults/kinds/feature.json", import.meta.url), "utf8")));

const loop = Kind.parse({
	...feature,
	machine: {
		id: "loop",
		version: "1",
		initial: "checking",
		states: {
			checking: { invoke: { src: "checks", onDone: { target: "done" }, onError: { target: "fixing" } } },
			fixing: { invoke: { src: "fix", onDone: { target: "checking" }, onError: { target: "stuck" } } },
			stuck: { tags: ["stuck"] },
			done: { type: "final" },
		},
	},
});

const library: Library = { kinds: { loop }, roles: { fix: "FIX" } };

const setup = (command: string | undefined, ran: (onBase: boolean, call: number) => CheckRan) => {
	const spawns: StepSpawn[] = [];
	const asks: { text: string; choices: readonly string[] }[] = [];
	const checks: { onBase: boolean; command: string }[] = [];
	const completed: number[] = [];

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body: "Kind: loop", refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 1, runCap: 99 }),
		spawn: async (params) => {
			spawns.push(params);

			return { id: `agent-${spawns.length}` };
		},
		ask: async (params) => void asks.push(params),
		send: async () => undefined,
		has: async () => false,
		complete: async (id) => void completed.push(id),
		handToUser: async () => undefined,
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => undefined,
		checkCommand: async () => command,
		runCheck: async (params) => {
			checks.push({ onBase: params.onBase, command: params.command });

			return ran(params.onBase, checks.length);
		},
	};

	return { runs: createRuns(host, library), spawns, asks, checks, completed };
};

const pass: CheckRan = { ok: true, out: "" };

const fail = (out: string): CheckRan => ({ ok: false, out });

describe("HU64", () => {
	it("hu64_checking_runs_the_projects_check_without_an_agent", async () => {
		const { runs, spawns, checks, completed } = setup("just ready", () => pass);

		await runs.owned(1);

		expect(spawns).toEqual([]);
		expect(checks).toEqual([{ onBase: false, command: "just ready" }]);
		expect(completed).toEqual([1]);
	});

	it("hu64_a_check_reruns_once", async () => {
		const flaky = setup("t", (_base, call) => (call === 1 ? fail("flake") : pass));

		await flaky.runs.owned(1);

		expect(flaky.checks).toHaveLength(2);
		expect(flaky.spawns).toEqual([]);
		expect(flaky.completed).toEqual([1]);

		const broken = setup("t", (base) => (base ? pass : fail("x")));

		await broken.runs.owned(1);

		expect(broken.checks.filter((c) => !c.onBase)).toHaveLength(2);
		expect(broken.spawns).toHaveLength(1);
	});

	it("hu64_the_fix_run_gets_the_failure", async () => {
		const { runs, spawns } = setup("t", (base) => (base ? pass : fail(`${"a".repeat(5000)}END`)));

		await runs.owned(1);

		const prompt = spawns[0]?.prompt ?? "";
		const tail = prompt.slice(prompt.indexOf("## The failing check's output\n") + 30);

		expect(tail).toBe(`${"a".repeat(3997)}END`);
	});

	it("hu64_the_fix_cap_holds_before_each_fix_run", async () => {
		const { runs, spawns, asks } = setup("t", (base) => (base ? pass : fail("x")));

		await runs.owned(1);

		for (const n of [1, 2]) await report(runs, `agent-${n}`);

		expect(spawns).toHaveLength(3);

		await report(runs, "agent-3");

		expect(spawns).toHaveLength(3);
		expect(asks.at(-1)).toMatchObject({ text: expect.stringContaining("3 fix runs"), choices: ["Run again", "Stop"] });
	});

	it("hu64_a_check_the_base_fails_too_is_stuck", async () => {
		const { runs, spawns, asks } = setup("just ready", () => fail("x"));

		await runs.owned(1);

		expect(spawns).toEqual([]);
		expect(asks[0]?.text).toContain("`just ready` also fails on the base");
	});

	it("hu64_no_check_command_is_stuck", async () => {
		const { runs, spawns, asks, checks } = setup(undefined, () => pass);

		await runs.owned(1);

		expect(spawns).toEqual([]);
		expect(checks).toEqual([]);
		expect(asks[0]?.text).toContain("check_missing");
	});

	it("hu64_the_check_holds_no_github_token", async () => {
		const env = { PATH: process.env.PATH, GH_TOKEN: "a", GITHUB_TOKEN: "b", KEEP: "c" };
		const ran = await runCheck('echo "[$GH_TOKEN][$GITHUB_TOKEN][$KEEP]"; exit 3', process.cwd(), env);

		expect(ran).toEqual({ ok: false, out: "[][][c]\n" });
	});
});
