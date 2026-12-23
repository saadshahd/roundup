import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { createRuns, type Host, type Library, type StepSpawn } from "../src/run.ts";
import { Kind } from "../src/schema.ts";

const fix = Kind.parse(JSON.parse(readFileSync(new URL("../defaults/kinds/fix.json", import.meta.url), "utf8")));

const library: Library = { kinds: { fix }, roles: { repro: "REPRO", build: "BUILD", fix: "FIX" } };

const REPRO = { commit: "abc", files: { "t.test.ts": "h1" } };

const world = (blobs: Record<string, string> = REPRO.files) => {
	const comments: { author: string; body: string }[] = [];
	const asks: { text: string; choices: readonly string[] }[] = [];
	const spawns: StepSpawn[] = [];
	const checks: { command: string; at: string | undefined }[] = [];
	const state = { reproduced: false };

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body: "Kind: fix", refs: [] }),
		pad: async () => "",
		comments: async () => comments,
		comment: async (_id, body) => void comments.push({ author: "hum", body }),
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

			return state.reproduced ? { ok: true, out: "" } : { ok: false, out: "boom" };
		},
		repro: async () => REPRO,
		blobs: async () => blobs,
	};

	const restart = () => createRuns(host, library);

	return { state, host, comments, asks, spawns, checks, restart };
};

describe("HU75", () => {
	it("hu75_the_proof_survives_a_restart_before_proving", async () => {
		const here = world();
		const before = here.restart();

		await before.owned(1);
		await before.reported({ agent: "agent-1", event: "done", check: "pnpm t" });
		here.checks.length = 0;
		here.state.reproduced = true;

		const after = here.restart();

		await after.step({ todo: 1, step: "proving", branch: "hum/1" });

		expect(here.checks.map((c) => c.command)).toEqual(["pnpm t", "pnpm t"]);
		expect(here.asks.some((ask) => ask.text.includes("no check command"))).toBe(false);
		expect(here.comments.every((c) => c.body.startsWith("hum-proof: "))).toBe(true);
	});

	it("hu75_the_proof_survives_a_restart_before_confirming", async () => {
		const here = world();
		const before = here.restart();

		await before.owned(1);
		await before.reported({ agent: "agent-1", event: "done", check: "pnpm t" });
		here.checks.length = 0;
		here.state.reproduced = true;

		here.state.reproduced = false;
		await here.restart().step({ todo: 1, step: "confirming", branch: "hum/1" });

		expect(here.checks[0]).toEqual({ command: "pnpm t", at: "abc" });
		expect(here.asks.some((ask) => ask.text.includes("no check command"))).toBe(false);
	});

	it("hu75_the_repro_files_still_count_after_a_restart", async () => {
		const here = world({ "t.test.ts": "changed" });
		const before = here.restart();

		await before.owned(1);
		await before.reported({ agent: "agent-1", event: "done", check: "pnpm t" });
		here.state.reproduced = true;
		await here.restart().step({ todo: 1, step: "proving", branch: "hum/1" });

		expect(here.spawns.at(-1)?.prompt).toContain("t.test.ts");
	});

	it("hu75_no_reported_check_still_parks", async () => {
		const here = world();

		await here.restart().step({ todo: 1, step: "proving", branch: "hum/1" });

		expect(here.asks.at(-1)).toEqual({ id: 1, text: "The repro step reported no check command. Run again, or stop?", choices: ["Run again", "Stop"] });
	});
});
