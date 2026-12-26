import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { createRuns, type Host, type Library, type StepSpawn } from "../src/run.ts";
import { Kind } from "../src/schema.ts";
import { report } from "./report.ts";

const read = (file: string) => readFileSync(new URL(`../${file}`, import.meta.url), "utf8");

const library: Library = { kinds: { fix: Kind.parse(JSON.parse(read("defaults/kinds/fix.json"))) }, roles: { repro: "REPRO ROLE" } };

const fakeHost = (thread: { author: string; body: string }[]) => {
	const spawns: StepSpawn[] = [];

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body: "Kind: fix", refs: ["plan"] }),
		pad: async (ref) => `pad ${ref}`,
		comments: async () => thread,
		settings: async () => ({ todosAtOnce: 2, runCap: 8 }),
		spawn: async (params) => {
			spawns.push(params);

			return { id: `agent-${spawns.length}` };
		},
		ask: async () => {},
		send: async () => {},
		has: async () => true,
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => {},
		complete: async () => undefined,
		handToUser: async () => undefined,
	};

	return { host, spawns, thread };
};

describe("HU69", () => {
	it("hu69_the_step_prompt_carries_the_comment_thread", async () => {
		const { host, spawns } = fakeHost([
			{ author: "you", body: "first-note" },
			{ author: "agent-9", body: "second-note" },
		]);

		await createRuns(host, library).owned(7);

		const prompt = spawns[0]?.prompt ?? "";

		expect(prompt).toContain("- you: first-note\n- agent-9: second-note");
		expect(prompt.indexOf("# Todo 7")).toBeLessThan(prompt.indexOf("pad plan"));
		expect(prompt.indexOf("pad plan")).toBeLessThan(prompt.indexOf("first-note"));
	});

	it("hu69_a_note_written_between_steps_reaches_the_next_step", async () => {
		const { host, spawns, thread } = fakeHost([]);
		const runs = createRuns(host, library);

		await runs.owned(7);

		expect(spawns[0]?.prompt).not.toContain("between-note");

		thread.push({ author: "you", body: "between-note" });
		await report(runs, "agent-1");

		expect(spawns[1]?.prompt).toContain("- you: between-note");
	});
});
