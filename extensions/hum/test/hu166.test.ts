import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { readChange } from "../src/change.ts";
import { createRuns, type Host, type Library, type StepSpawn } from "../src/run.ts";
import type { Saved } from "../src/saved.ts";
import { Kind } from "../src/schema.ts";
import { report } from "./report.ts";

const read = (file: string) => readFileSync(new URL(`../${file}`, import.meta.url), "utf8");

const library: Library = { kinds: { docs: Kind.parse(JSON.parse(read("defaults/kinds/docs.json"))) }, roles: { build: "BUILD" } };

const CALLS = ["base", "requiresPr", "push", "openPr", "armAutoMerge", "linkPr", "land"] as const;

const world = (failing: Set<string> = new Set(), pr = true) => {
	const spawns: StepSpawn[] = [];
	const asked: { text: string; choices: readonly string[] }[] = [];
	const calls: string[] = [];
	const kept = new Map<number, Saved | undefined>();
	let opened = 0;

	const via = <A extends unknown[], R>(name: string, fn: (...args: A) => Promise<R>) => async (...args: A): Promise<R> => {
		calls.push(name);

		if (failing.has(name)) throw new Error(`${name} broke`);

		return fn(...args);
	};

	const host: Host = {
		todo: via("todo", async (id: number) => ({ id, title: "Fix the docs", body: "Kind: docs", refs: [] })),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 1, runCap: 99 }),
		spawn: async (params) => (spawns.push(params), { id: `agent-${spawns.length}` }),
		ask: async ({ text, choices }) => void asked.push({ text, choices }),
		send: async () => undefined,
		has: async () => true,
		complete: async () => undefined,
		handToUser: async () => undefined,
		takeBack: async () => undefined,
		worktree: via("worktree", async () => undefined),
		openPr: via("openPr", async () => ({ number: ++opened })),
		armAutoMerge: via("armAutoMerge", async () => undefined),
		linkPr: via("linkPr", async () => undefined),
		commit: async () => undefined,
		land: via("land", async () => ({ merged: true as const })),
		checkCommand: async () => "true",
		runCheck: async () => ({ ok: true, out: "" }),
		base: via("base", async () => "main"),
		requiresPr: via("requiresPr", async () => pr),
		syncBase: via("syncBase", async () => undefined),
		push: via("push", async () => undefined),
		patchId: async () => "p",
		owned: async () => [1],
		load: async (id) => kept.get(id),
		save: async (id, record) => void kept.set(id, record),
	};

	return { spawns, asked, calls, failing, opened: () => opened, runs: createRuns(host, library) };
};

const reported = async (failing: string) => {
	const w = world(new Set(), failing !== "land" && failing !== "syncBase");

	await w.runs.owned(1);
	w.failing.add(failing);

	const heard = await report(w.runs, "agent-1");

	return { ...w, heard };
};

describe("HU166", () => {
	it("hu166_each_failing_host_call_leaves_a_question", async () => {
		for (const call of CALLS) {
			const { asked, heard } = await reported(call);
			const question = asked.at(-1);

			expect(question?.text, call).toContain(`${call} broke`);
			expect(question?.text, call).toMatch(/^The (step \w+ stopped on an error|pull request could not go on)/);
			expect(question?.choices, call).toEqual(["Run again", "Stop"]);
			expect(heard, call).toEqual({ done: true });
		}
	});

	it("hu166_the_reporting_agent_hears_it_was_taken", async () => {
		const { heard } = await reported("push");

		expect(heard).toEqual({ done: true });
	});

	it("hu166_existing_guards_keep_their_questions", async () => {
		const { asked } = await reported("syncBase");

		expect(asked.at(-1)).toEqual({ text: "The change is ready and not landed: syncBase broke. Land again, or stop?", choices: ["Land again", "Stop"] });
	});

	it("hu166_a_failing_start_leaves_a_question", async () => {
		const w = world(new Set(["worktree"]));

		await w.runs.owned(1);

		expect(w.asked.at(-1)?.text).toContain("worktree broke");
		expect(w.asked.at(-1)?.choices).toEqual(["Run again", "Stop"]);
	});

	it("hu166_run_again_reruns_the_current_step", async () => {
		const w = await reported("requiresPr");

		const before = w.asked.length;

		w.failing.clear();
		w.calls.length = 0;
		await w.runs.answered(1, { choice: "Run again" });

		expect(w.spawns).toHaveLength(1);
		expect(w.calls).toContain("push");
		expect(w.asked).toHaveLength(before);
	});

	it("hu166_run_again_opens_no_second_pr", async () => {
		const w = await reported("armAutoMerge");

		expect(w.opened()).toBe(1);

		const before = w.asked.length;

		w.failing.clear();
		await w.runs.answered(1, { choice: "Run again" });

		expect(w.opened()).toBe(1);
		expect(w.asked).toHaveLength(before);
	});

	it("hu166_stop_ends_the_todo", async () => {
		const w = await reported("push");

		await w.runs.answered(1, { choice: "Stop" });

		expect(w.spawns).toHaveLength(1);
		expect(w.asked).toHaveLength(1);
	});

	it("hu166_a_repo_without_origin_head_compares_with_the_base_branch", () => {
		const cwd = mkdtempSync(join(tmpdir(), "hu166-"));
		const git = (...args: string[]) => execFileSync("git", args, { cwd, encoding: "utf8" });

		git("init", "-q", "-b", "main");
		git("config", "user.email", "a@b.c");
		git("config", "user.name", "a");
		writeFileSync(join(cwd, "a.md"), "1\n");
		git("add", ".");
		git("commit", "-qm", "base");
		git("switch", "-qc", "hum/1");
		writeFileSync(join(cwd, "a.md"), "1\n2\n");
		git("commit", "-qam", "change");

		const change = readChange(cwd, { loosenedCheck: { added: [], removed: [] }, enginePackage: "x", lockfiles: [] }, "main");

		expect(change.files).toEqual([{ path: "a.md", added: 1, removed: 0 }]);
	});
});
