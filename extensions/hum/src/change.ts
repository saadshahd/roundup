import { execFileSync } from "node:child_process";
import type { Change } from "./decide/risk.ts";
import type { HumConfig } from "./schema.ts";

type Rules = Pick<HumConfig, "loosenedCheck" | "enginePackage" | "lockfiles">;

const git = (args: readonly string[], cwd: string): string => execFileSync("git", [...args], { cwd, encoding: "utf8" }).trim();

export const readChange = (cwd: string, { loosenedCheck, enginePackage, lockfiles }: Rules, against: string): Change => {
	const base = git(["merge-base", "HEAD", against], cwd);
	const lines = git(["diff", "--numstat", base, "HEAD"], cwd).split("\n").filter((line) => line !== "").map((line) => line.split("\t"));
	const edits = git(["diff", "-U0", base, "HEAD"], cwd).split("\n");
	const matches = (prefix: string, patterns: readonly string[]) => edits.some((line) => line.startsWith(prefix) && !line.startsWith(`${prefix}${prefix}`) && patterns.some((pattern) => new RegExp(pattern).test(line.slice(1))));
	const pinned = ["package.json", ...lockfiles];
	const pinChanged = pinned.some((path) => git(["diff", "-U0", base, "HEAD", "--", path], cwd).split("\n").some((line) => /^[+-](?![+-])/.test(line) && line.includes(enginePackage)));

	return {
		paths: lines.map(([, , path = ""]) => path),
		files: lines.map(([plus = "0", minus = "0", path = ""]) => ({ path, added: Number(plus) || 0, removed: Number(minus) || 0 })),
		size: lines.reduce((sum, [plus = "0", minus = "0"]) => sum + (Number(plus) || 0) + (Number(minus) || 0), 0),
		loosened: matches("+", loosenedCheck.added) || matches("-", loosenedCheck.removed),
		pinChanged,
	};
};
