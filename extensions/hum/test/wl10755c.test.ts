import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { createRuns, type Host, type Library, type StepSpawn } from "../src/run.ts";
import { Kind } from "../src/schema.ts";
import type { Saved } from "../src/saved.ts";

const read = (file: string) => readFileSync(new URL(`../${file}`, import.meta.url), "utf8");

const library: Library = { kinds: { docs: Kind.parse(JSON.parse(read("defaults/kinds/docs.json"))) }, roles: { build: "BUILD" } };

const world = (ended: string | undefined) => {
	const spawns: StepSpawn[] = [];
	const asked: { text: string; choices: readonly string[] }[] = [];
	const kept = new Map<number, Saved | undefined>();

	const host: Host = {
		todo: async (id) => ({ id, title: "Fix the docs", body: "Kind: docs", refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 1, runCap: 99 }),
		spawn: async (params) => {
			spawns.push(params);

			return { id: `agent-${spawns.length}` };
		},
		ask: async ({ text, choices }) => void asked.push({ text, choices }),
		send: async () => undefined,
		has: async () => true,
		ended: async () => ended,
		complete: async () => undefined,
		handToUser: async () => undefined,
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => {},
		owned: async () => [1],
		load: async (id) => kept.get(id),
		save: async (id, record) => void kept.set(id, record),
	};

	return { host, spawns, asked, kept };
};

/** A run with Agent `agent-1` on the build state, saved, then hum started anew over it. */
const restarted = async (ended: string | undefined) => {
	const first = world(undefined);
	const early = createRuns(first.host, library);

	await early.owned(1);

	const second = world(ended);

	second.kept.set(1, first.kept.get(1));

	const runs = createRuns(second.host, library);

	await runs.restore();

	return { ...second, runs };
};

describe("WL10755c", () => {
	it("wl10755c_a_run_whose_agent_ended_becomes_stuck_with_a_restart", async () => {
		const { asked, spawns, kept } = await restarted("host_died");

		expect(spawns).toHaveLength(0);
		expect(asked.at(-1)?.text).toContain("host_died");
		expect(asked.at(-1)?.choices).toEqual(["Restart", "Stop"]);
		expect(kept.get(1)?.run?.why).toContain("host_died");
	});

	it("wl10755c_a_run_with_a_live_agent_is_left_alone", async () => {
		const { asked, spawns } = await restarted(undefined);

		expect(asked).toEqual([]);
		expect(spawns).toHaveLength(0);
	});

	it("wl10755c_restart_starts_the_state_with_a_new_agent", async () => {
		const { runs, spawns, kept } = await restarted("host_died");

		await runs.answered(1, { choice: "Restart" });

		expect(spawns).toHaveLength(1);
		expect(spawns[0]?.name).toBeTruthy();
		expect(kept.get(1)?.run?.agent).toBe("agent-1");
		expect(kept.get(1)?.run?.held).toBeUndefined();
	});
});
