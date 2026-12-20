import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { createRuns, type Host, type StepSpawn } from "../src/run.ts";
import type { Saved } from "../src/saved.ts";
import { Kind } from "../src/schema.ts";

const feature = Kind.parse(JSON.parse(readFileSync(new URL("../defaults/kinds/feature.json", import.meta.url), "utf8")));

const CLEAR = "Kind: feature\n\n## Outcome\nA hum row says why it waits.\n\n## Done when\nThe row's chip names the cause.";

const setup = (body: string) => {
	const spawns: StepSpawn[] = [];
	const saved: (Saved | undefined)[] = [];
	let n = 0;

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body, refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 1, runCap: 99 }),
		spawn: async (params) => (spawns.push(params), { id: `agent-${++n}` }),
		ask: async () => undefined,
		send: async () => undefined,
		complete: async () => undefined,
		handToUser: async () => undefined,
		openPr: async () => ({ number: 1 }),
		armAutoMerge: async () => undefined,
		has: async () => true,
		save: async (_id, record) => void saved.push(record),
	};

	return { spawns, saved, runs: createRuns(host, { kinds: { feature }, roles: { ideate: "IDEATE", "shape": "SHAPE", plan: "PLAN", "plan-after-talk": "PLAN-AFTER" } }) };
};

describe("HU121", () => {
	it("hu121_a_talk_turn_that_just_ends_leaves_the_talk_waiting", async () => {
		const { spawns, runs } = setup("Kind: feature");

		await runs.owned(1);
		await runs.idle("agent-1");

		expect(spawns).toHaveLength(1);
		expect(spawns[0]?.prompt).toContain("IDEATE");
	});

	it("hu121_agreed_ends_the_talk_and_starts_plan", async () => {
		const { spawns, runs } = setup("Kind: feature");

		await runs.owned(1);
		await runs.idle("agent-1");
		await runs.reported({ agent: "agent-1", event: "agreed" });
		await runs.reported({ agent: "agent-2", event: "agreed" });

		expect(spawns.map((spawn) => spawn.prompt.split("\n")[0])).toEqual(["IDEATE", "SHAPE", "PLAN-AFTER"]);
	});

	it("hu121_a_clear_todo_starts_at_plan_with_talk_skipped", async () => {
		const { spawns, saved, runs } = setup(CLEAR);

		await runs.owned(1);

		expect(spawns).toHaveLength(1);
		expect(spawns[0]?.prompt).toContain("PLAN");
		expect(saved.at(-1)?.run?.skipped).toEqual(["ideating", "shaping"]);
	});

	it("hu121_an_unclear_todo_starts_at_talk", async () => {
		const { spawns, saved, runs } = setup("Kind: feature\n\n## Outcome\nMake it better.");

		await runs.owned(1);

		expect(spawns[0]?.prompt).toContain("IDEATE");
		expect(saved.at(-1)?.run?.skipped).toBeUndefined();
	});
});
