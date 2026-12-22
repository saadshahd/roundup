import { execFile } from "node:child_process";
import type { PathRule } from "./schema.ts";

const ALL_KINDS = "*";

export const proofFor = (rule: PathRule, kind: string): string | undefined => rule.proofs?.[kind] ?? rule.proofs?.[ALL_KINDS];

export type CheckRan = { readonly ok: boolean; readonly out: string };

const GITHUB_TOKENS = new Set(["GH_TOKEN", "GITHUB_TOKEN"]);

export const runCheck = (command: string, cwd: string, env: NodeJS.ProcessEnv = process.env): Promise<CheckRan> =>
	new Promise((resolve) => {
		const clean = Object.fromEntries(Object.entries(env).filter(([key]) => !GITHUB_TOKENS.has(key)));

		execFile("sh", ["-c", 'exec 2>&1; eval "$1"', "sh", command], { cwd, env: clean, maxBuffer: 64 * 1024 * 1024 }, (error, stdout) => resolve({ ok: error === null, out: stdout }));
	});

export const tailOf = (out: string, bytes: number): string => {
	const raw = Buffer.from(out);

	return raw.length <= bytes ? out : raw.subarray(raw.length - bytes).toString();
};
