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
	const dir = mkdtempSync(join(tmpdir(), "wl10755d-"));
	const root = join(dir, "project");

	execFileSync("git", ["init", "-q", "-b", "main", root]);
	git(root, "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "base");
	git(root, "worktree", "add", "-q", "-b", "hum/1", join(dir, "wt"));

	return { root, worktree: join(dir, "wt") };
};

const world = (commit: Host["commit"]) => {
	const calls: string[] = [];
	const asked: { text: string; choices: readonly string[] }[] = [];

	const host: Host = {
		todo: async (id) => ({ id, title: "Fix the docs", body: "Kind: docs", refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 1, runCap: 99 }),
		spawn: async () => ({ id: "agent-1" }),
		ask: async ({ text, choices }) => void asked.push({ text, choices }),
		send: async () => undefined,
		has: async () => true,
		complete: async () => undefined,
		handToUser: async () => undefined,
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => {},
		commit,
		land: async () => ({ merged: true }),
		checkCommand: async () => "true",
		runCheck: async ({ branch }) => {
			calls.push(`check ${branch}`);

			return { ok: true, out: "" };
		},
		base: async () => "main",
		requiresPr: async () => false,
		push: async () => undefined,
		patchId: async () => "p",
	};

	return { runs: createRuns(host, library), calls, asked };
};

describe("WL10755d", () => {
	it("wl10755d_a_builders_changes_are_committed_before_the_check", async () => {
		const { root, worktree } = project();
		const { runs, calls } = world(hostIn(root).commit);

		await runs.owned(1);
		writeFileSync(join(worktree, "a.md"), "docs");
		await runs.ended("agent-1", "done");

		expect(git(worktree, "status", "--porcelain")).toBe("");
		expect(git(worktree, "log", "-1", "--format=%s")).toBe("#1 Fix the docs");
		expect(git(worktree, "show", "--name-only", "--format=", "HEAD")).toBe("a.md");
		expect(calls).toContain("check hum/1");
	});

	it("wl10755d_a_clean_worktree_makes_no_commit", async () => {
		const { root, worktree } = project();
		const { runs } = world(hostIn(root).commit);
		const before = git(worktree, "rev-parse", "HEAD");

		await runs.owned(1);
		await runs.ended("agent-1", "done");

		expect(git(worktree, "rev-parse", "HEAD")).toBe(before);
	});

	it("wl10755d_a_failed_commit_makes_the_run_stuck", async () => {
		const { runs, calls, asked } = world(async () => {
			throw new Error("fatal: index.lock exists.");
		});

		await runs.owned(1);
		await runs.ended("agent-1", "done");

		expect(calls.some((call) => call.startsWith("check"))).toBe(false);
		expect(asked.at(-1)?.text).toContain("fatal: index.lock exists.");
		expect(asked.at(-1)?.choices).toEqual(["Restart", "Stop"]);
	});
});
