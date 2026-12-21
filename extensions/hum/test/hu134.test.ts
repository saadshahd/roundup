import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { pushBase, syncBase } from "../src/base.ts";
import { createRuns, type Host } from "../src/run.ts";
import type { Saved } from "../src/saved.ts";
import { Kind } from "../src/schema.ts";
import { buttonsOf, landedIn, rowsOf } from "./panel.ts";

const docs = Kind.parse(JSON.parse(readFileSync(new URL("../defaults/kinds/docs.json", import.meta.url), "utf8")));

const made: string[] = [];

afterEach(() => made.splice(0).forEach((dir) => rmSync(dir, { recursive: true, force: true })));

const git = (cwd: string, ...args: string[]): string =>
	execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t.invalid", ...args], { cwd, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim();

const commit = (cwd: string, file: string, text = file): void => {
	writeFileSync(join(cwd, file), text);
	git(cwd, "add", file);
	git(cwd, "commit", "-m", file);
};

/** A Project on `main` and, unless `alone`, its remote and a colleague's clone of it. */
const repos = (alone = false) => {
	const root = mkdtempSync(join(tmpdir(), "hu134-"));
	const [remote, project, colleague] = [join(root, "remote.git"), join(root, "project"), join(root, "colleague")];

	made.push(root);
	git(root, "init", "-q", "-b", "main", project);
	commit(project, "first");

	if (!alone) {
		git(root, "clone", "-q", "--bare", project, remote);
		git(project, "remote", "add", "origin", remote);
		git(root, "clone", "-q", remote, colleague);
	}

	return { root, remote, project, colleague };
};

/** hum on a docs Todo whose Landing rebases `hum/1` on the local base and fast-forwards it, over real git. */
const hum = (project: string, saved?: Saved) => {
	const asks: { text: string; choices: readonly string[] }[] = [];
	const panels: Panel[] = [];
	const spawns: string[] = [];
	const done: number[] = [];
	const agents = ["agent-1", "agent-2", "agent-3"];
	const tree = `${project}-hum-1`;

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body: "Kind: docs", refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 1, runCap: 99 }),
		spawn: async ({ prompt }) => {
			spawns.push(prompt);

			return { id: agents[spawns.length - 1] ?? "agent-n" };
		},
		ask: async (params) => void asks.push(params),
		send: async () => undefined,
		has: async () => false,
		complete: async (id) => void done.push(id),
		handToUser: async () => undefined,
		openPr: async () => ({ number: 7 }),
		armAutoMerge: async () => undefined,
		show: async (panel) => void panels.push(panel),
		checkCommand: async () => "true",
		runCheck: async () => ({ ok: true, out: "" }),
		owned: async () => (saved === undefined ? [] : [1]),
		load: async () => saved,
		base: async () => "main",
		syncBase: (base) => syncBase(project, base),
		pushBase: (base) => pushBase(project, base),
		land: async () => {
			try {
				git(tree, "rebase", "main");
			} catch {
				git(tree, "rebase", "--abort");

				return { refused: "landing_conflict: notes" };
			}

			git(project, "merge", "--ff-only", "hum/1");

			return { merged: true };
		},
	};

	const runs = createRuns(host, { kinds: { docs }, roles: { build: "BUILD", fix: "FIX" } });

	return {
		runs, asks, panels, spawns, done,
		cause: () => rowsOf(panels.at(-1))[0]?.chip,
		buttons: () => buttonsOf(panels.at(-1), "wait-1").map((button) => button.label),
		/** Takes the Todo and ends its build step with `file` committed on `hum/1`. */
		build: async (file: string, text?: string) => {
			git(project, "worktree", "add", "-q", "-b", "hum/1", tree);
			commit(tree, file, text);
			await runs.owned(1);
			await runs.ended("agent-1", "done");
		},
	};
};

describe("HU134", { timeout: 20_000 }, () => {
	it("hu134_a_base_behind_its_remote_lands_and_is_pushed", async () => {
		const { project, remote, colleague } = repos();
		const h = hum(project);

		commit(colleague, "theirs");
		git(colleague, "push", "-q", "origin", "main");
		await h.build("ours");

		expect(h.asks).toEqual([]);
		expect(h.done).toEqual([1]);
		expect(landedIn(h.panels.at(-1))).toBe(1);
		expect(git(remote, "log", "--format=%s", "main").split("\n")).toEqual(["ours", "theirs", "first"]);
	});

	it("hu134_push_again_lands_a_base_the_remote_already_holds", async () => {
		const { project, colleague } = repos();
		// The record hum kept of the owner's idea on 2026-12-21, less its counts.
		const kept = JSON.parse(`{"run":{"kind":"docs","state":"merging","talks":true,"log":["run"],"fixRuns":[],"entered":"merging","last":"2","unpushed":true,"held":"stuck","why":"landed locally, not pushed"},"ask":{"text":"Push again, or stop?","choices":["Push again","Stop"]}}`);
		const h = hum(project, kept);

		commit(colleague, "theirs");
		git(colleague, "push", "-q", "origin", "main");
		await h.runs.restore();
		expect(h.buttons()).toEqual(["Push again", "Stop"]);
		await h.runs.answered(1, { text: "Push again" });

		expect(h.done).toEqual([1]);
		expect(h.asks).toEqual([]);
	});

	it("hu134_a_project_with_no_remote_lands", async () => {
		const { project } = repos(true);
		const h = hum(project);

		await h.build("ours");

		expect(h.asks).toEqual([]);
		expect(h.done).toEqual([1]);
		expect(git(project, "log", "-1", "--format=%s", "main")).toBe("ours");
	});

	it("hu134_a_base_that_moved_apart_names_the_step_and_lands_after_it", async () => {
		const { project, remote, colleague } = repos();
		const h = hum(project);

		commit(colleague, "theirs");
		git(colleague, "push", "-q", "origin", "main");
		commit(project, "unpushed");
		await h.build("ours");

		expect(h.cause()).toMatch(/^not landed: .*git pull --rebase origin main/);
		expect(h.buttons()).toEqual(["Land again", "Stop"]);
		expect(git(project, "log", "-1", "--format=%s", "main")).toBe("unpushed");

		git(project, "pull", "-q", "--rebase", "origin", "main");
		await h.runs.answered(1, { text: "Land again" });

		expect(h.done).toEqual([1]);
		expect(git(remote, "log", "--format=%s", "main").split("\n")).toEqual(["ours", "unpushed", "theirs", "first"]);
	});

	it("hu134_a_refused_push_gives_gits_reason_and_push_again_pushes", async () => {
		const { project, remote } = repos();
		const h = hum(project);

		// Git refuses a push to a branch that is checked out: a refusal with no hook script to run.
		git(remote, "config", "core.bare", "false");
		await h.build("ours");

		expect(h.cause()).toBe("landed locally, not pushed: the remote refused the push: refusing to update checked out branch: refs/heads/main");
		expect(h.buttons()).toEqual(["Push again", "Stop"]);

		git(remote, "config", "core.bare", "true");

		const before = h.panels.length;

		await h.runs.answered(1, { text: "Push again" });

		expect(h.panels.slice(before).map((panel) => panel.elements["wait-1-track"])).toContainEqual(expect.objectContaining({ kind: "step-track", at: 5, label: "hum" }));
		expect(h.done).toEqual([1]);
		expect(git(remote, "log", "-1", "--format=%s", "main")).toBe("ours");
	});

	it("hu134_run_again_after_a_conflict_sends_an_agent_to_settle_it", async () => {
		const { project, colleague } = repos();
		const h = hum(project);

		commit(colleague, "notes", "theirs");
		git(colleague, "push", "-q", "origin", "main");
		await h.build("notes", "ours");

		expect(h.buttons()).toEqual(["Rebuild on main", "Stop"]);

		await h.runs.answered(1, { text: "Run again" });

		expect(h.spawns).toHaveLength(2);
		expect(h.spawns[1]).toContain("FIX");
		expect(h.spawns[1]).toContain("git rebase main");
	});
});
