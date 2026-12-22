import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { createRuns, type Host, type Library } from "../src/run.ts";
import { Kind } from "../src/schema.ts";
import { hostIn } from "./dollar.ts";

const read = (file: string) => readFileSync(new URL(`../${file}`, import.meta.url), "utf8");

const library: Library = { kinds: { docs: Kind.parse(JSON.parse(read("defaults/kinds/docs.json"))) }, roles: { build: "BUILD" } };

const git = (cwd: string, ...args: string[]) => execFileSync("git", args, { cwd, encoding: "utf8" }).trim();

const project = () => {
	const dir = mkdtempSync(join(tmpdir(), "hu86-"));
	const root = join(dir, "project");

	execFileSync("git", ["init", "-q", "-b", "main", root]);
	git(root, "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "base");
	git(root, "worktree", "add", "-q", "-b", "hum/1", join(dir, "wt"));

	return { root, worktree: join(dir, "wt") };
};

const world = () => {
	const calls: string[] = [];

	const host: Host = {
		todo: async (id) => ({ id, title: "Fix the docs", body: "Kind: docs", refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 1, runCap: 99 }),
		spawn: async () => ({ id: "agent-1" }),
		ask: async () => undefined,
		send: async () => undefined,
		has: async () => true,
		complete: async (id) => void calls.push(`complete ${id}`),
		handToUser: async () => undefined,
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => {},
		commit: async (branch) => {
			calls.push(`commit ${branch}`);
		},
		land: async (agent) => {
			calls.push(`land ${agent}`);

			return { merged: true };
		},
		checkCommand: async () => "true",
		runCheck: async () => ({ ok: true, out: "" }),
		base: async () => "main",
		requiresPr: async () => false,
		push: async () => undefined,
		patchId: async () => "p",
	};

	return { runs: createRuns(host, library), calls };
};

describe("HU86", () => {
	it("hu86_idle_commits_the_change_and_advances_the_todo", async () => {
		const { root, worktree } = project();

		writeFileSync(join(worktree, "a.md"), "docs");

		await hostIn(root).commit?.("hum/1", "#1 Fix the docs");

		expect(git(worktree, "status", "--porcelain")).toBe("");
		expect(git(worktree, "log", "-1", "--format=%s")).toBe("#1 Fix the docs");
		expect(git(worktree, "show", "--name-only", "--format=", "HEAD")).toBe("a.md");
	});

	it("hu86_idle_with_no_change_makes_no_commit", async () => {
		const { root, worktree } = project();
		const before = git(worktree, "rev-parse", "HEAD");

		await hostIn(root).commit?.("hum/1", "#1 t");

		expect(git(worktree, "rev-parse", "HEAD")).toBe(before);
	});

	it("hu86_a_docs_todo_goes_from_build_to_landed", async () => {
		const { runs, calls } = world();

		await runs.owned(1);
		await runs.idle("agent-1");

		expect(calls).toEqual(["commit hum/1", "land agent-1", "complete 1"]);
	});

	it("hu86_ended_after_idle_advances_once", async () => {
		const { runs, calls } = world();

		await runs.owned(1);
		await runs.idle("agent-1");
		await runs.ended("agent-1", "done");
		await runs.idle("agent-1");

		expect(calls.filter((call) => call.startsWith("land"))).toEqual(["land agent-1"]);
	});
});
