import { execFile } from "node:child_process";
import { runCheck } from "./checks.ts";

type Ran = { readonly ok: boolean; readonly out: string };

export type Change = {
	readonly branch: string;
	readonly base: string;
	readonly title: string;
	readonly body: string;
	readonly check?: string;
};

export type Runner = {
	readonly git: (args: readonly string[]) => Promise<Ran>;
	readonly check: (command: string) => Promise<boolean>;
	readonly requiresPr: boolean;
	readonly tokenStartsChecks: boolean;
	readonly tokenCanMerge: boolean;
	readonly openPr: (change: Change) => Promise<{ readonly number: number }>;
	readonly armAutoMerge: (number: number) => Promise<void>;
};

export type LandReport =
	| { readonly type: "landed" }
	| { readonly type: "opened"; readonly number: number }
	| { readonly type: "ready"; readonly branch: string; readonly base: string; readonly title: string; readonly body: string }
	| { readonly type: "question"; readonly text: string; readonly choices: readonly string[] }
	| { readonly type: "failed"; readonly why: "conflict" | "check" | "push"; readonly detail: string };

const failed = (why: "conflict" | "check" | "push", detail: string): LandReport => ({ type: "failed", why, detail });

export const landFromRunner = async (runner: Runner, change: Change): Promise<LandReport> => {
	const fetched = await runner.git(["fetch", "origin", change.base]);

	if (!fetched.ok) return failed("push", "the base was not fetched");

	if (!(await runner.git(["rebase", `origin/${change.base}`])).ok) {
		await runner.git(["rebase", "--abort"]);

		return failed("conflict", `the branch does not rebase on ${change.base}`);
	}

	if (change.check !== undefined && !(await runner.check(change.check))) return failed("check", change.check);

	if (!runner.requiresPr) {
		const pushed = await runner.git(["push", "origin", `HEAD:refs/heads/${change.base}`]);

		return pushed.ok ? { type: "landed" } : failed("push", "the base is not a fast-forward of the branch");
	}

	const pushed = await runner.git(["push", "--force-with-lease", "origin", `HEAD:refs/heads/${change.branch}`]);

	if (!pushed.ok) return failed("push", `${change.branch} was not pushed`);

	if (!runner.tokenStartsChecks) return { type: "ready", branch: change.branch, base: change.base, title: change.title, body: change.body };

	const { number } = await runner.openPr(change);

	if (runner.tokenCanMerge) {
		await runner.armAutoMerge(number);

		return { type: "opened", number };
	}

	return { type: "question", text: `Pull request #${number} needs your approval to merge: the CI token cannot merge it.`, choices: ["Approved"] };
};

const run = (file: string, args: readonly string[], cwd: string): Promise<Ran> =>
	new Promise((resolve) => {
		execFile(file, [...args], { cwd }, (error, stdout, stderr) => resolve({ ok: error === null, out: `${stdout}${stderr}` }));
	});

export const cloneTools = (cwd: string): Pick<Runner, "git" | "check"> => ({
	git: (args) => run("git", args, cwd),
	check: async (command) => (await runCheck(command, cwd)).ok,
});
