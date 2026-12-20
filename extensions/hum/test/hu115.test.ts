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
	const dir = mkdtempSync(join(tmpdir(), "hu115-"));
	const root = join(dir, "project");

	execFileSync("git", ["init", "-q", "-b", "main", root]);
	git(root, "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "base");
	git(root, "worktree", "add", "-q", "-b", "hum/1", join(dir, "wt"));

	return { root, worktree: join(dir, "wt") };
};

/** A world whose `commit` is `commit` and that notes each call in order. */
const world = (commit: Host["commit"], asked: string[] = []) => {
	const calls: string[] = [];

	const host: Host = {
		todo: async (id) => ({ id, title: "Fix the docs", body: "Kind: docs", refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 1, runCap: 99 }),
		spawn: async () => ({ id: "agent-1" }),
		ask: async ({ text }) => void asked.push(text),
		send: async () => undefined,
		has: async () => true,
		complete: async (id) => void calls.push(`complete ${id}`),
		handToUser: async () => undefined,
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => {},
		commit: async (branch, message) => {
			calls.push(`commit ${branch}`);
			await commit?.(branch, message);
		},
		land: async (agent) => {
			calls.push(`land ${agent}`);

			return { merged: true };
		},
		checkCommand: async () => "true",
		runCheck: async () => {
			calls.push("check");

			return { ok: true, out: "" };
		},
		base: async () => "main",
		requiresPr: async () => false,
		push: async () => undefined,
		patchId: async () => "p",
	};

	return { runs: createRuns(host, library), calls };
};

describe("HU115", () => {
	it("hu115_an_ended_builder_is_committed_before_the_check", async () => {
		const { root, worktree } = project();
		const real = hostIn(root).commit;
		const { runs, calls } = world(real);

		await runs.owned(1);
		writeFileSync(join(worktree, "a.md"), "docs");
		await runs.ended("agent-1", "done");

		expect(git(worktree, "status", "--porcelain")).toBe("");
		expect(git(worktree, "log", "-1", "--format=%s")).toBe("#1 Fix the docs");
		expect(calls.indexOf("commit hum/1")).toBe(0);
		expect(calls.indexOf("commit hum/1")).toBeLessThan(calls.findIndex((call) => call === "check" || call.startsWith("land")));
	});

	it("hu115_ended_after_idle_commits_once", async () => {
		const { runs, calls } = world(undefined);

		await runs.owned(1);
		await runs.idle("agent-1");
		await runs.ended("agent-1", "done");

		expect(calls.filter((call) => call.startsWith("commit"))).toEqual(["commit hum/1"]);
	});

	it("hu115_a_failed_commit_holds_the_todo", async () => {
		const asked: string[] = [];

		const { runs, calls } = world(async () => {
			throw new Error("index.lock exists.");
		}, asked);

		await runs.owned(1);
		await runs.ended("agent-1", "done");

		expect(calls.some((call) => call === "check" || call.startsWith("land") || call.startsWith("complete"))).toBe(false);
		expect(asked).toEqual([]);
	});
});
