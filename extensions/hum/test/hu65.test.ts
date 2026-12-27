import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import type { CheckRan } from "../src/checks.ts";
import { createRuns, type Host, type Library, type StepSpawn } from "../src/run.ts";
import { Kind } from "../src/schema.ts";
import { report } from "./report.ts";

const fix = Kind.parse(JSON.parse(readFileSync(new URL("../defaults/kinds/fix.json", import.meta.url), "utf8")));

const library: Library = { kinds: { fix }, roles: { repro: "REPRO", build: "BUILD", fix: "FIX" } };

const REPRO = { commit: "abc", files: { "t.test.ts": "h1" } };

const setup = (ran: (call: number, at: string | undefined) => CheckRan, blobs: Record<string, string> = REPRO.files) => {
	const spawns: StepSpawn[] = [];
	const asks: { text: string; choices: readonly string[] }[] = [];
	const checks: { command: string; at: string | undefined }[] = [];

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body: "Kind: fix", refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 1, runCap: 99 }),
		spawn: async (params) => {
			spawns.push(params);

			return { id: `agent-${spawns.length}` };
		},
		ask: async (params) => void asks.push(params),
		send: async () => undefined,
		has: async () => false,
		complete: async () => undefined,
		handToUser: async () => undefined,
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => undefined,
		checkCommand: async () => "pnpm t",
		runCheck: async ({ command, at }) => {
			checks.push({ command, at });

			return ran(checks.length, at);
		},
		repro: async () => REPRO,
		blobs: async () => blobs,
	};

	return { runs: createRuns(host, library), spawns, asks, checks };
};

const pass: CheckRan = { ok: true, out: "" };

const fail: CheckRan = { ok: false, out: "boom" };

const reported = async (ran: (call: number, at: string | undefined) => CheckRan, blobs?: Record<string, string>) => {
	const here = setup(ran, blobs);

	await here.runs.owned(1);
	await here.runs.reported({ agent: "agent-1", event: "done", check: "pnpm t" });

	return here;
};

describe("HU65", () => {
	it("hu65_the_repro_step_reports_its_check", async () => {
		const { runs } = await reported(() => fail);

		expect(runs.proof(1)).toEqual({ check: "pnpm t", ...REPRO });
	});

	it("hu65_shows_bug_needs_every_run_to_fail", async () => {
		const ok = await reported(() => fail);

		expect(ok.checks).toEqual([{ command: "pnpm t", at: "abc" }, { command: "pnpm t", at: "abc" }]);
		expect(ok.spawns).toHaveLength(1);
		expect(ok.asks.at(-1)?.choices).toEqual(["Go on"]);

		const passes = await reported((call) => (call === 2 ? pass : fail));

		expect(passes.asks.at(-1)?.text).toContain("does not show the bug");
		expect(passes.spawns).toHaveLength(1);
	});

	it("hu65_objecting_offers_go_on", async () => {
		const goOn = await reported(() => fail);

		await goOn.runs.answered(1, { choice: "Go on" });

		expect(goOn.spawns[1]?.prompt).toContain("BUILD");
		expect(fix.machine.states.objecting?.after).toBeUndefined();

		const objected = await reported(() => fail);

		await objected.runs.answered(1, { text: "it fails for another reason" });

		expect(objected.spawns[1]?.prompt).toContain("REPRO");
		expect(objected.spawns[1]?.prompt).toContain("it fails for another reason");
	});

	const proving = async (ran: (call: number) => CheckRan, blobs?: Record<string, string>) => {
		const here = await reported((call) => (call <= 2 ? fail : ran(call)), blobs);

		await here.runs.answered(1, { choice: "Go on" });
		await report(here.runs, "agent-2");

		return here;
	};

	it("hu65_bug_gone_needs_every_run_to_pass", async () => {
		const good = await proving(() => pass);

		expect(good.checks.slice(2).every((c) => c.at === undefined && c.command === "pnpm t")).toBe(true);

		const bad = await proving((call) => (call === 4 ? fail : pass));

		expect(bad.spawns.at(-1)?.prompt).toContain("FIX");
		expect(bad.spawns.at(-1)?.prompt).toContain("boom");
	});

	it("hu65_editing_the_repro_files_goes_to_a_fix", async () => {
		const { spawns } = await proving(() => pass, { "t.test.ts": "changed" });

		expect(spawns.at(-1)?.prompt).toContain("FIX");
		expect(spawns.at(-1)?.prompt).toContain("t.test.ts");
	});
});
