import { execFile } from "node:child_process";
import { writeFile } from "node:fs/promises";
import * as z from "zod";
import { type Change, cloneTools, type LandReport, landFromRunner, type Runner } from "./land.ts";

/** What `gh` printed and whether it succeeded. */
type Gh = (args: readonly string[]) => Promise<{ readonly ok: boolean; readonly out: string }>;

/** One `CiKind` line (`landed`, `ready` or `question`); the runner's outbox adds the hold and the report id when it queues the line (HU11b). */
export type LandLine =
	| { readonly type: "landed" }
	| { readonly type: "ready"; readonly branch: string; readonly base: string; readonly title: string; readonly body: string }
	| { readonly type: "question"; readonly text: string; readonly choices: readonly string[] };

const gh: Gh = (args) =>
	new Promise((resolve) => {
		execFile("gh", [...args], (error, stdout, stderr) => resolve({ ok: error === null, out: error === null ? stdout : `${stdout}${stderr}` }));
	});

const Rules = z.array(z.object({ type: z.string(), parameters: z.object({ required_approving_review_count: z.number().optional() }).optional() }));

const Repository = z.object({ permissions: z.object({ admin: z.boolean().optional(), maintain: z.boolean().optional(), push: z.boolean().optional() }) });

const parsed = <T>(schema: z.ZodType<T>, text: string): T | undefined => {
	try {
		const result = schema.safeParse(JSON.parse(text));

		return result.success ? result.data : undefined;
	} catch {
		return undefined;
	}
};

/** An App installation token is `ghs_…` and differs from the workflow's own `GITHUB_TOKEN`, which starts no checks. */
const startsChecks = (env: NodeJS.ProcessEnv): boolean => {
	const token = env.GH_TOKEN ?? "";

	return token.startsWith("ghs_") && token !== env.GITHUB_TOKEN;
};

/**
 * The runner for the clone at `cwd`: the base's rules, the token's powers and the pull request calls all
 * read through `gh api` and `gh pr`, and the repository is `repo` (`owner/name`). The token merges
 * alone when it is an admin, or can push and the base asks for no approving review.
 */
export const ghRunner = async (run: Gh, env: NodeJS.ProcessEnv, cwd: string, repo: string, base: string): Promise<Runner> => {
	const rules = parsed(Rules, (await run(["api", `repos/${repo}/rules/branches/${base}`])).out) ?? [];
	const power = parsed(Repository, (await run(["api", `repos/${repo}`])).out)?.permissions;

	const needsApproval = rules.some((rule) => rule.type === "pull_request" && (rule.parameters?.required_approving_review_count ?? 0) > 0);

	return {
		...cloneTools(cwd),
		requiresPr: rules.some((rule) => rule.type === "pull_request"),
		tokenStartsChecks: startsChecks(env),
		tokenCanMerge: power?.admin === true || (power?.push === true && !needsApproval),
		openPr: async (change) => {
			const made = await run(["pr", "create", "--repo", repo, "--head", change.branch, "--base", change.base, "--title", change.title, "--body", change.body]);
			const number = Number(/\/pull\/(\d+)/.exec(made.out)?.[1]);

			if (!made.ok || !Number.isInteger(number)) throw new Error("the pull request was not opened");

			return { number };
		},
		armAutoMerge: async (number) => {
			await run(["pr", "merge", String(number), "--repo", repo, "--auto", "--merge"]);
		},
	};
};

/** The outbox report for what landing ended with; `opened` writes none, since auto-merge lands it (HU39). */
export const reportOf = (report: LandReport): LandLine | undefined => {
	switch (report.type) {
		case "landed":
			return { type: "landed" };
		case "opened":
			return undefined;
		case "ready":
			return { type: "ready", branch: report.branch, base: report.base, title: report.title, body: report.body };
		case "question":
			return { type: "question", text: report.text, choices: report.choices };
		case "failed":
			return { type: "question", text: `Landing failed (${report.why}): ${report.detail}`, choices: [] };
	}
};

/** Ends a CI step: a step with no change calls nothing; otherwise the report lines for the outbox, as JSON, one per line. */
export const landStep = async (runner: Runner | undefined, change: Change | undefined): Promise<readonly string[]> => {
	if (runner === undefined || change === undefined) return [];

	const line = reportOf(await landFromRunner(runner, change));

	return line === undefined ? [] : [JSON.stringify(line)];
};

/** What the runner's `ci.land` action is given: the clone, the repository, the base, the step's summary and the Project's check command, and the file its report lines go to. */
export const LandArgs = z.object({
	cwd: z.string(),
	repo: z.string(),
	base: z.string(),
	branch: z.string(),
	title: z.string(),
	body: z.string(),
	check: z.string().optional(),
	out: z.string(),
});

/** HU39: lands the step's change with the real `gh` and writes its report lines to `args.out`, which the runner's outbox reads. */
export const landOnRunner = async (args: z.infer<typeof LandArgs>, env: NodeJS.ProcessEnv = process.env): Promise<void> => {
	const lines = await (async () => {
		try {
			const runner = await ghRunner(gh, env, args.cwd, args.repo, args.base);

			return await landStep(runner, { branch: args.branch, base: args.base, title: args.title, body: args.body, check: args.check });
		} catch (error) {
			return [JSON.stringify({ type: "question", text: `Landing failed: ${error instanceof Error ? error.message : "no cause"}`, choices: [] })];
		}
	})();

	await writeFile(args.out, lines.map((line) => `${line}\n`).join(""));
};
