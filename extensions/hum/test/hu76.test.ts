import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import shipped from "../defaults/hum.json" with { type: "json" };
import { readChange } from "../src/change.ts";
import { HumConfig } from "../src/schema.ts";
import { placeChange } from "../src/decide/risk.ts";

const run = (cwd: string, ...args: string[]) => execFileSync("git", args, { cwd, encoding: "utf8" });

const ENGINE = shipped.enginePackage;

const branchWith = (base: Record<string, string>, files: Record<string, string>): string => {
	const root = mkdtempSync(join(tmpdir(), "hu76-"));
	const origin = join(root, "origin");

	const put = (cwd: string, tree: Record<string, string>) =>
		Object.entries(tree).forEach(([path, text]) => {
			mkdirSync(join(cwd, path, ".."), { recursive: true });
			writeFileSync(join(cwd, path), text);
		});

	mkdirSync(origin);
	run(origin, "init", "-q", "-b", "main");
	run(origin, "config", "user.email", "t@t");
	run(origin, "config", "user.name", "t");
	put(origin, base);
	run(origin, "add", ".");
	run(origin, "commit", "-qm", "base");

	const clone = join(root, "clone");

	run(root, "clone", "-q", origin, clone);
	run(clone, "config", "user.email", "t@t");
	run(clone, "config", "user.name", "t");
	put(clone, files);
	run(clone, "add", ".");
	run(clone, "commit", "-qm", "branch");

	return clone;
};

const BASE = { "package.json": `{\n"dependencies": {\n"${ENGINE}": "1.0.0",\n"other": "1.0.0"\n}\n}\n`, "bun.lock": `${ENGINE} 1.0.0\nother 1.0.0\n`, "src/a.ts": "a\n" };

describe("HU76", () => {
	it("hu76_a_changed_pin_line_sets_pin_changed", () => {
		for (const file of ["package.json", "bun.lock"] as const) {
			const change = readChange(branchWith(BASE, { [file]: BASE[file].replace("1.0.0", "2.0.0") }), shipped, "origin/main");

			expect(change.pinChanged, file).toBe(true);
		}
	});

	it("hu76_other_lines_and_files_leave_pin_changed_false", () => {
		const other = readChange(branchWith(BASE, { "package.json": BASE["package.json"].replace('"other": "1.0.0"', '"other": "2.0.0"') }), shipped, "origin/main");
		const elsewhere = readChange(branchWith(BASE, { "src/a.ts": `${ENGINE}\n` }), shipped, "origin/main");

		expect(other.pinChanged).toBe(false);
		expect(elsewhere.pinChanged).toBe(false);
	});

	it("hu76_a_pin_change_overrides_the_size_level", () => {
		const change = readChange(branchWith(BASE, { "package.json": BASE["package.json"].replace("1.0.0", "2.0.0") }), shipped, "origin/main");
		const policy = HumConfig.parse({ ...shipped, paths: [], strictPaths: [], launches: [] });
		const plain = placeChange({ ...change, pinChanged: false }, policy, new Map(), { now: 0, base: "main" });
		const pinned = placeChange(change, policy, new Map(), { now: 0, base: "main" });

		expect(pinned.steps).toContainEqual({ step: "engine-pin" });
		expect(pinned.level).not.toBe(plain.level);
	});
});
