import { fileURLToPath } from "node:url";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { type Change, type Histories, type Label, placeChange, type Policy, usualSize } from "../src/decide/risk.ts";
import { type CapEntry, runCapAsk, runCapReached } from "../src/run-cap.ts";
import { HumConfig, Kind } from "../src/schema.ts";

const read = (file: string) => JSON.parse(readFileSync(new URL(`../${file}`, import.meta.url), "utf8"));

const hum = HumConfig.parse(read("defaults/hum.json"));

const NOW = Date.parse("2026-11-08");

const policy = (over: Partial<Policy> = {}): Policy => ({
	...hum,
	paths: [
		{ glob: "ui/**", level: "low", limit: { fixes: 1, of: 4 } },
		{ glob: "docs/**", level: "low" },
		{ glob: "billing/**", level: "critical", proofs: { refactor: "existing tests pass", "*": "a day on the canary" } },
	],
	strictPaths: ["migrations/**", "secrets/**"],
	...over,
});

const change = (paths: string[], over: Partial<Change> = {}): Change => ({ paths, size: 5, loosened: false, pinChanged: false, ...over });

const labelled = (glob: string, labels: Label[]): Histories => new Map([[glob, { sizes: labels.map(() => 5), labels }]]);

const place = (c: Change, p = policy(), histories: Histories = new Map(), moment: { now: number; base: string } = { now: NOW, base: "main" }) => placeChange(c, p, histories, moment);

const levelOf = (c: Change, p?: Policy, histories?: Histories, moment?: { now: number; base: string }) => place(c, p, histories, moment).level.name;

const TWENTY_SIZES = Array.from({ length: 20 }, (_, i) => i + 1);

describe("HU23", () => {
	it("hu23_the_decide_rules_give_hums_risk", () => {
		expect(levelOf(change(["ui/a.tsx"]), undefined, labelled("ui/**", ["fixed", "clean", "clean", "clean"]))).toBe("low");

		const piled = place(change(["ui/a.tsx"]), undefined, labelled("ui/**", ["fixed", "reverted", "clean", "clean"]));

		expect(piled.level.name).toBe("medium");
		expect(piled.steps).toContainEqual({ step: "fix-limit", glob: "ui/**", level: "medium", breaks: 2, limit: 1 });
		expect(levelOf(change(["ui/a.tsx"]), undefined, labelled("ui/**", ["clean", "clean", "clean", "clean", "fixed", "reverted"]))).toBe("low");

		expect(levelOf(change(["billing/invoice.ts"]))).toBe("critical");
		expect(levelOf(change(["docs/a.md", "billing/b.ts"]))).toBe("critical");

		const migration = place(change(["docs/a.md", "migrations/0007_drop_column.sql"]));

		expect(migration.level.name).toBe("critical");
		expect(migration.steps).toContainEqual({ step: "data-or-secret", path: "migrations/0007_drop_column.sql" });

		const dated = policy({ launches: [{ glob: "ui/**", level: "high", from: "2026-11-01", until: "2026-11-15" }] });
		const onBranch = policy({ launches: [{ glob: "ui/**", level: "high", base: "release/*" }] });

		expect(levelOf(change(["ui/a.tsx"]), dated)).toBe("high");
		expect(levelOf(change(["ui/a.tsx"]), dated, new Map(), { now: Date.parse("2026-11-15"), base: "main" })).toBe("low");
		expect(levelOf(change(["ui/a.tsx"]), onBranch)).toBe("low");
		expect(levelOf(change(["ui/a.tsx"]), onBranch, new Map(), { now: NOW, base: "release/2" })).toBe("high");

		expect(place(change(["docs/a.md", "tools/gen/x.ts"])).unclear).toEqual(["tools/gen/x.ts"]);
		expect(levelOf(change(["only/new.ts"]))).toBe("low");

		for (const path of [".hum/hum.json", "adapters/linear.ts", ".github/workflows/ci.yml", ".husky/pre-push", ".claude/settings.json"]) {
			expect(place(change(["docs/a.md", path])).steps).toContainEqual({ step: "own-config", path });
		}

		expect(place(change(["docs/a.md", "package.json"], { pinChanged: true })).steps).toContainEqual({ step: "engine-pin" });
		expect(levelOf(change(["docs/a.md", "package.json"]))).toBe("low");
		expect(levelOf(change(["docs/a.md"], { loosened: true }))).toBe("medium");

		expect(usualSize(TWENTY_SIZES, hum.sizeRange)).toBeCloseTo(18.1, 1);
		expect(usualSize(TWENTY_SIZES.slice(1), hum.sizeRange)).toBeUndefined();

		const sized = new Map([["docs/**", { sizes: TWENTY_SIZES, labels: [] }]]);

		expect([19, 18].map((size) => levelOf(change(["docs/a.md"], { size }), undefined, sized))).toEqual(["medium", "low"]);
	});

	it("hu23_no_token_cap_remains", () => {
		const token = `${"token"}${"Cap"}|${"token"}-${"cap"}`;
		const dir = fileURLToPath(new URL("../", import.meta.url));
		const files = ["src", "test", "defaults"].flatMap((sub) => readdirSync(join(dir, sub), { recursive: true, encoding: "utf8" }).map((file) => join(dir, sub, file)));
		const sources = files.filter((file) => /\.(ts|json)$/.test(file));

		expect(sources.length).toBeGreaterThan(8);
		expect(sources.filter((file) => new RegExp(token).test(readFileSync(file, "utf8")))).toEqual([]);
	});

	it("hu23_the_run_cap_asks_the_user_at_the_setting", () => {
		const runs = (n: number): CapEntry[] => Array.from({ length: n }, () => "run");
		const cap = Number(read("rup-extension.json").settings.find((s: { name: string }) => s.name === "runCap").default);

		expect(cap).toBe(8);
		expect([7, 8].map((n) => runCapReached(runs(n), cap))).toEqual([false, true]);
		expect(runCapReached([...runs(8), "answered", ...runs(3)], cap)).toBe(false);
		expect(runCapReached(["answered", ...runs(8)], cap)).toBe(true);
		expect(runCapAsk(cap)).toEqual({ question: "Keep going? 8 runs since your last answer", choices: ["Continue", "Stop"] });
	});

	it("hu23_max_fix_runs_stays_in_the_kinds", () => {
		expect(hum.maxFixRuns).toBe(3);

		for (const name of hum.kinds) expect(() => Kind.parse(read(`defaults/kinds/${name}.json`))).not.toThrow();
	});
});
