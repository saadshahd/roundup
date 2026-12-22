import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import shipped from "../defaults/hum.json" with { type: "json" };
import { hostOf } from "../src/index.ts";
import { labelsFor } from "../src/labels.ts";
import { fakeDollar } from "./dollar.ts";

const git = (cwd: string, ...args: string[]) => execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", ...args], { cwd, encoding: "utf8" });

const project = (files: readonly string[]) => {
	const root = join(mkdtempSync(join(tmpdir(), "hu98-")), "project");

	execFileSync("git", ["init", "-q", "-b", "main", root]);
	git(root, "commit", "-q", "--allow-empty", "-m", "base");
	git(root, "checkout", "-q", "-b", "hum/1");

	for (const file of files) {
		mkdirSync(join(root, file, ".."), { recursive: true });
		writeFileSync(join(root, file), "x");
	}

	git(root, "add", "-A");
	git(root, "commit", "-q", "--allow-empty", "-m", "change");
	git(root, "checkout", "-q", "main");

	return root;
};

const opened = async (files: readonly string[]) => {
	const sent: { labels: readonly string[] }[] = [];

	const host = hostOf(
		// SAFETY: hostOf reads only `show` from `on`, which this test never calls.
		Object.assign(() => ({}), { show: async () => undefined }) as never,
		fakeDollar({
			daemon: { ping: async () => ({ project: project(files) }) },
			github: { prCreate: async (p) => (sent.push(p), { number: 3, missingLabels: ["grow"] }), branchRules: async () => ({ requiresPr: true }), prAutoMerge: async () => ({}) },
		}),
	);

	const result = await host.openPr({ branch: "hum/1", base: "main", title: "T", body: "B" });

	return { sent, result };
};

describe("HU98 github.prCreate labels a pull request by the paths it changes", () => {
	it("hu98_the_defaults_label_grow_for_agents_claude_and_github", () => {
		expect(shipped.growthLabels).toEqual([
			{ glob: "AGENTS.md", label: "grow" },
			{ glob: ".claude/**", label: "grow" },
			{ glob: ".github/**", label: "grow" },
		]);
	});

	it("hu98_a_matching_path_labels_at_creation", async () => {
		expect(labelsFor([".github/workflows/a.yml", ".claude/x.md", "src/a.ts"], shipped.growthLabels)).toEqual(["grow"]);

		const { sent } = await opened([".claude/skills/a.md"]);

		expect(sent.map((call) => call.labels)).toEqual([["grow"]]);
	});

	it("hu98_no_match_no_label", async () => {
		const { sent } = await opened(["src/a.ts"]);

		expect(sent.map((call) => call.labels)).toEqual([[]]);
	});

	it("hu98_a_missing_label_does_not_stop_the_pull_request", async () => {
		const { result } = await opened(["AGENTS.md"]);

		expect(result).toMatchObject({ number: 3, missingLabels: ["grow"] });
	});
});
