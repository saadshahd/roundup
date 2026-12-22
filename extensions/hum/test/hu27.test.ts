import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { register } from "../src/index.ts";
import { type Dollar, fakeDollar } from "./dollar.ts";
import type { ReadyChange } from "../src/run.ts";
import { type Change, cloneTools, landFromRunner, type Runner } from "../src/land.ts";


type Hook = (dollar: Dollar, frame: { readonly id: number; readonly event: string; readonly ready: ReadyChange }) => Promise<void>;

const ENV = { ...process.env, GIT_AUTHOR_NAME: "t", GIT_AUTHOR_EMAIL: "t@t", GIT_COMMITTER_NAME: "t", GIT_COMMITTER_EMAIL: "t@t" };

const git = (cwd: string, ...args: string[]) => execFileSync("git", args, { cwd, env: ENV, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim();

const fixture = () => {
	const root = mkdtempSync(join(tmpdir(), "hu27-"));
	const origin = join(root, "origin.git");
	const clone = join(root, "clone");
	const other = join(root, "other");

	mkdirSync(origin);
	git(origin, "init", "--bare", "-b", "main");
	git(root, "clone", origin, clone);
	git(clone, "config", "user.name", "t");
	git(clone, "config", "user.email", "t@t");
	writeFileSync(join(clone, "a.txt"), "a\n");
	git(clone, "add", ".");
	git(clone, "commit", "-m", "base");
	git(clone, "push", "origin", "HEAD:main");
	git(clone, "checkout", "-b", "hum/1");
	writeFileSync(join(clone, "b.txt"), "b\n");
	git(clone, "add", ".");
	git(clone, "commit", "-m", "the change");
	git(root, "clone", origin, other);
	writeFileSync(join(other, "c.txt"), "c\n");
	git(other, "add", ".");
	git(other, "commit", "-m", "base moved");
	git(other, "push", "origin", "HEAD:main");

	return { origin, clone };
};

const change = (check = "test -f b.txt"): Change => ({ branch: "hum/1", base: "main", title: "Add b", body: "Adds b.", check });

type Calls = { opened: number[]; armed: number[]; pushes: string[] };

const runner = (clone: string, over: Partial<Runner> = {}) => {
	const calls: Calls = { opened: [], armed: [], pushes: [] };
	const tools = cloneTools(clone);

	const full: Runner = {
		git: async (args) => {
			if (args[0] === "push") calls.pushes.push(args.join(" "));

			return tools.git(args);
		},
		check: tools.check,
		requiresPr: false,
		tokenStartsChecks: false,
		tokenCanMerge: false,
		openPr: async () => {
			calls.opened.push(7);

			return { number: 7 };
		},
		armAutoMerge: async (number) => {
			calls.armed.push(number);
		},
		...over,
	};

	return { full, calls };
};

describe("HU27", () => {
	it("hu27_a_cleared_change_fast_forwards_from_the_runner", async () => {
		const { origin, clone } = fixture();
		const { full, calls } = runner(clone);

		const report = await landFromRunner(full, change());

		expect(report).toEqual({ type: "landed" });
		expect(git(origin, "log", "--format=%s", "main")).toEqual("the change\nbase moved\nbase");
		expect(calls.pushes).toEqual(["push origin HEAD:refs/heads/main"]);
	});

	it("hu27_a_failing_check_lands_nothing", async () => {
		const { origin, clone } = fixture();
		const { full } = runner(clone);

		const report = await landFromRunner(full, change("false"));

		expect(report).toMatchObject({ type: "failed", why: "check" });
		expect(git(origin, "log", "--format=%s", "main")).toEqual("base moved\nbase");
	});

	it("hu27_a_required_pr_is_opened_by_roundup_and_armed_once_open", async () => {
		const { clone } = fixture();
		const { full, calls } = runner(clone, { requiresPr: true });
		const report = await landFromRunner(full, change());

		if (report.type !== "ready") throw new Error("the step did not report ready");

		expect(report).toEqual({ type: "ready", branch: "hum/1", base: "main", title: "Add b", body: "Adds b." });
		expect(calls.opened).toEqual([]);

		const order: string[] = [];
		const hooks: Record<string, Hook> = {};

		const $ = fakeDollar({
			daemon: { ping: async () => ({ project: clone }) },
			github: {
				prCreate: async (p) => {
					order.push(`create ${p.head} ${p.base} ${p.title}`);

					return { number: 7, missingLabels: [] };
				},
				prAutoMerge: async (p) => {
					order.push(`arm ${p.number}`);

					return {};
				},
				branchRules: async () => ({ requiresPr: true }),
			},
		});

		// SAFETY: the fake keeps each hook by event name, and the `ready` frame goes only to the `todo` hook.
		const on = ((event: string, hook: Hook) => {
			hooks[event] = hook;

			return {};
		}) as Parameters<typeof register>[0];

		register(on, null, $);
		await hooks.todo?.($, { id: 1, event: "ready", ready: report });

		expect(order).toEqual(["create hum/1 main Add b", "arm 7"]);
	});

	it("hu27_merging_waits_for_approval_when_the_token_cannot_merge", async () => {
		const { clone } = fixture();
		const { full, calls } = runner(clone, { requiresPr: true, tokenStartsChecks: true, tokenCanMerge: false });

		const report = await landFromRunner(full, change());

		expect(report).toMatchObject({ type: "question", text: expect.stringContaining("#7") });
		expect(calls.opened).toEqual([7]);
		expect(calls.armed).toEqual([]);
	});

	it("hu27_an_app_token_that_can_merge_opens_and_arms", async () => {
		const { clone } = fixture();
		const { full, calls } = runner(clone, { requiresPr: true, tokenStartsChecks: true, tokenCanMerge: true });

		expect(await landFromRunner(full, change())).toEqual({ type: "opened", number: 7 });
		expect(calls.armed).toEqual([7]);
	});
});
