import { execFileSync } from "node:child_process";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { createRuns, type Host } from "../src/run.ts";
import { Kind } from "../src/schema.ts";
import docs from "../defaults/kinds/docs.json" with { type: "json" };
import { hostIn } from "./dollar.ts";
import { report } from "./report.ts";

const git = (cwd: string, ...args: string[]) => execFileSync("git", args, { cwd, encoding: "utf8" }).trim();

const project = () => {
	const root = join(mkdtempSync(join(tmpdir(), "hu122-")), "project");

	execFileSync("git", ["init", "-q", "-b", "main", root]);
	git(root, "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "base");

	return root;
};

const world = (over: Partial<Host>) => {
	const asked: string[] = [];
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
		complete: async () => undefined,
		handToUser: async () => undefined,
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => undefined,
		checkCommand: async () => "true",
		runCheck: async () => (calls.push("check"), { ok: true, out: "" }),
		...over,
	};

	return { asked, calls, runs: createRuns(host, { kinds: { docs: Kind.parse(docs) }, roles: {} }) };
};

describe("HU122", () => {
	it("hu122_taking_a_todo_makes_its_worktree", async () => {
		const root = project();
		let seen = "";

		const { runs } = world({
			worktree: hostIn(root).worktree,
			spawn: async () => {
				seen = git(root, "worktree", "list", "--porcelain");

				return { id: "agent-1" };
			},
		});

		await runs.owned(1);

		expect(seen).toContain("branch refs/heads/hum/1");
	});

	it("hu122_a_failed_commit_is_retried_and_never_asked", async () => {
		let tries = 0;

		const flaky = world({
			commit: async () => {
				tries += 1;

				if (tries < 3) throw new Error("index.lock exists.");
			},
		});

		await flaky.runs.owned(1);
		await report(flaky.runs, "agent-1");

		expect(tries).toBe(3);
		expect(flaky.calls).toContain("check");
		expect(flaky.asked).toEqual([]);

		const broken = world({
			commit: async () => {
				throw new Error("index.lock exists.");
			},
		});

		await broken.runs.owned(1);
		await report(broken.runs, "agent-1");

		expect(broken.calls).not.toContain("check");
		expect(broken.asked).toEqual([]);
	});
});
