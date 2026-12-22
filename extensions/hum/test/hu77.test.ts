import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { createRuns, type Host, type Library, type StepSpawn } from "../src/run.ts";
import { Kind } from "../src/schema.ts";

const fix = Kind.parse(JSON.parse(readFileSync(new URL("../defaults/kinds/fix.json", import.meta.url), "utf8")));

const library: Library = { kinds: { fix }, roles: { repro: "REPRO", build: "BUILD", fix: "FIX" } };

const REPRO = { commit: "abc", files: { "t.test.ts": "h1" } };

const world = (blobs: Record<string, string> = REPRO.files, seeded: string[] = []) => {
	const comments: { author: string; body: string }[] = seeded.map((body) => ({ author: "hum", body }));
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

const GOOD = `hum-proof: ${JSON.stringify({ check: "pnpm t", ...REPRO })}`;

describe("HU77", () => {
	it("hu77_a_malformed_proof_comment_parks_the_todo", async () => {
		for (const bad of ["hum-proof: {", 'hum-proof: {"x":1}']) {
			for (const step of ["proving", "confirming"]) {
				const here = world(REPRO.files, [bad]);

				await here.restart().step({ todo: 1, step, branch: "hum/1" });

				expect(here.asks.at(-1)).toEqual({ id: 1, text: "The repro step reported no check command. Run again, or stop?", choices: ["Run again", "Stop"] });
			}
		}
	});

	it("hu77_a_later_well_formed_proof_is_still_used", async () => {
		const here = world(REPRO.files, ["hum-proof: {", GOOD]);

		here.state.reproduced = true;
		await here.restart().step({ todo: 1, step: "proving", branch: "hum/1" });

		expect(here.checks.map((c) => c.command)).toEqual(["pnpm t", "pnpm t"]);
		expect(here.asks.some((ask) => ask.text.includes("no check command"))).toBe(false);
	});
});
