import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { hostIn } from "./dollar.ts";

const git = (cwd: string, ...args: string[]) => execFileSync("git", args, { cwd, encoding: "utf8" }).trim();

const project = () => {
	const dir = mkdtempSync(join(tmpdir(), "hu87-"));
	const root = join(dir, "project");

	execFileSync("git", ["init", "-q", "-b", "main", root]);
	git(root, "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "base");
	git(root, "worktree", "add", "-q", "-b", "hum/1", join(dir, "wt"));
	writeFileSync(join(dir, "wt", "a.md"), "docs");
	git(join(dir, "wt"), "add", "-A");
	git(join(dir, "wt"), "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "change");

	return { root, worktree: join(dir, "wt"), host: hostIn(root) };
};

describe("HU87", () => {
	it("hu87_worktree_of_runs_in_the_project_folder", async () => {
		const { host, worktree } = project();

		expect(process.cwd()).not.toBe(worktree);
		expect((await host.runCheck?.({ command: "pwd -P", branch: "hum/1", onBase: false }))?.out.trim()).toBe(execFileSync("realpath", [worktree], { encoding: "utf8" }).trim());
	});

	it("hu87_worktree_of_finds_the_projects_worktree", async () => {
		const { host } = project();

		expect(Object.keys((await host.blobs?.("hum/1", ["a.md"])) ?? {})).toEqual(["a.md"]);
	});

	it("hu87_base_branch_runs_in_the_project_folder", async () => {
		const { host } = project();

		expect(await host.base?.()).toBe("main");
	});

	it("hu87_the_base_check_runs_in_the_project_folder", async () => {
		const { host, root } = project();

		expect((await host.runCheck?.({ command: "pwd -P", branch: "hum/1", onBase: true }))?.out.trim()).toBe(execFileSync("realpath", [root], { encoding: "utf8" }).trim());
	});

	it("hu87_the_landing_diff_runs_in_the_project_folder", async () => {
		const { host } = project();

		expect(await host.patchId?.("hum/1")).toMatch(/^[0-9a-f]+$/);
	});
});
