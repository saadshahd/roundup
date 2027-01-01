import { execFile } from "node:child_process";
import { promisify } from "node:util";

const run = promisify(execFile);

const git = async (cwd: string, ...args: readonly string[]): Promise<string> => (await run("git", [...args], { cwd })).stdout.trim();

const holds = (cwd: string, ...args: readonly string[]): Promise<boolean> => git(cwd, ...args).then(() => true, () => false);

const CAUSES = [/^remote: error: (.+)/m, /^remote: (.*denied.*)/im, /^fatal: (.+)/m, /^error: (?!failed to push)(.+)/m, /^ ! (.+)/m];

const reasonOf = (said: string): string =>
	(CAUSES.map((cause) => cause.exec(said)?.[1]).find((line) => line !== undefined) ?? said.trim().split("\n").at(-1) ?? "").trim().replace(/\.$/, "");

const orReason = async (work: Promise<unknown>, lead: string): Promise<void> => {
	try {
		await work;
	} catch (error) {
		throw new Error(`${lead}: ${reasonOf(error instanceof Error && "stderr" in error ? String(error.stderr) : String(error))}`);
	}
};

const standing = async (project: string, base: string): Promise<"no-remote" | "alone" | "behind" | "ahead"> => {
	if ((await git(project, "remote")) === "") return "no-remote";

	await orReason(git(project, "fetch", "origin"), "the remote did not answer");

	const remote = `refs/remotes/origin/${base}`;

	if (!(await holds(project, "rev-parse", "--verify", "--quiet", remote))) return "alone";

	if (await holds(project, "merge-base", "--is-ancestor", base, remote)) return "behind";

	if (await holds(project, "merge-base", "--is-ancestor", remote, base)) return "ahead";

	throw new Error(`${base} here and on the remote each have commits the other lacks. Run \`git pull --rebase origin ${base}\` in the Project's folder`);
};

export const syncBase = async (project: string, base: string): Promise<void> => {
	if ((await standing(project, base)) === "behind") await orReason(git(project, "merge", "--ff-only", `refs/remotes/origin/${base}`), `${base} cannot take the remote's newer commits`);
};

export const pushBase = async (project: string, base: string): Promise<void> => {
	const at = await standing(project, base);

	if (at === "alone" || at === "ahead") await orReason(git(project, "push", "origin", base), "the remote refused the push");
};

export const bringBase = async (worktree: string, base: string): Promise<{ readonly conflicts: readonly string[] }> => {
	await orReason(git(worktree, "fetch", "origin", base), "the remote did not answer");

	try {
		await git(worktree, "-c", "user.name=hum", "-c", "user.email=hum@roundup.invalid", "merge", "--no-edit", `refs/remotes/origin/${base}`);

		return { conflicts: [] };
	} catch {
		const left = (await git(worktree, "diff", "--name-only", "--diff-filter=U")).split("\n").filter((path) => path !== "");

		if (left.length === 0) throw new Error(`the base could not be brought into the branch`);

		return { conflicts: left };
	}
};
