import { fileURLToPath } from "node:url";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { createRuns, type Host, type Library, type StepSpawn } from "../src/run.ts";
import { Kind } from "../src/schema.ts";

const read = (file: string) => readFileSync(new URL(`../${file}`, import.meta.url), "utf8");

const library: Library = { kinds: { fix: Kind.parse(JSON.parse(read("defaults/kinds/fix.json"))) }, roles: { repro: "REPRO ROLE" } };

/** A fake host: `$` answers from memory, and the spawns and asks it was given are kept. */
const fakeHost = (todosAtOnce = 2, body = "Kind: fix") => {
	const spawns: StepSpawn[] = [];
	const asks: { id: number; text: string; choices: readonly string[] }[] = [];
	const sent: { agent: string; body: string }[] = [];

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body, refs: ["plan"] }),
		pad: async (ref) => `pad ${ref}`,
		comments: async () => [],
		settings: async () => ({ todosAtOnce, runCap: 8 }),
		spawn: async (params) => {
			spawns.push(params);

			return { id: `agent-${spawns.length}` };
		},
		ask: async (params) => void asks.push(params),
		send: async (agent, body) => void sent.push({ agent, body }),
		has: async () => true,
		complete: async () => undefined,
		handToUser: async () => undefined,
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => {},
	};

	return { host, spawns, asks, sent };
};

describe("HU24a", () => {
	it("hu24a_owned_starts_a_step_agent_in_a_worktree", async () => {
		const { host, spawns, asks } = fakeHost();
		const runs = createRuns(host, library);

		await runs.owned(7);

		expect(spawns).toHaveLength(1);
		expect(spawns[0]).toMatchObject({ todo: 7, worktree: { branch: "hum/7" } });
		expect(spawns[0]?.prompt).toContain("REPRO ROLE");
		expect(spawns[0]?.prompt).toContain("pad plan");

		await runs.ended("agent-1", "done");

		expect(spawns).toHaveLength(2);
		expect(spawns[1]).toMatchObject({ todo: 7, worktree: { branch: "hum/7" } });

		const kindless = fakeHost(2, "no kind");
		await createRuns(kindless.host, library).owned(1);

		expect(kindless.spawns).toEqual([]);
		expect(kindless.asks).toEqual([{ id: 1, text: expect.any(String), choices: ["fix"] }]);
		expect(asks).toEqual([]);
	});

	it("hu24a_hum_sets_no_timer", () => {
		const timer = /\b(setTimeout|setInterval|setImmediate)\b|\bcron\b|node-schedule/;
		const walk = (dir: string): string[] => readdirSync(dir, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(join(dir, e.name)) : [join(dir, e.name)]));
		const sources = walk(fileURLToPath(new URL("../src", import.meta.url))).filter((file) => file.endsWith(".ts") && !file.endsWith("intake.ts"));

		expect(sources.length).toBeGreaterThan(0);
		expect(sources.filter((file) => timer.test(readFileSync(file, "utf8")))).toEqual([]);
	});

	it("hu24a_at_most_the_todos_at_once_setting_run", async () => {
		const { host, spawns } = fakeHost(2);
		const runs = createRuns(host, library);

		await runs.owned(1);
		await runs.owned(2);
		await runs.owned(3);

		expect(spawns.map((s) => s.todo)).toEqual([1, 2]);

		await runs.ended("agent-1", "error");

		expect(spawns.map((s) => s.todo)).toEqual([1, 2, 3]);
	});
});
