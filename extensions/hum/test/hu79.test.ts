import { readFileSync } from "node:fs";
import { describe, expect, it, vi } from "vitest";
import { register } from "../src/index.ts";

import { fakeDollar } from "./dollar.ts";

const read = (file: string) => readFileSync(new URL(`../${file}`, import.meta.url), "utf8");

type Spawn = Parameters<ReturnType<typeof fakeDollar>["agents"]["spawn"]>[0];

const start = async (show: () => Promise<void>) => {
	vi.stubEnv("GITHUB_RUN_ID", undefined);
	const spawned: Spawn[] = [];

	const dollar = fakeDollar({
		daemon: { ping: async () => ({ project: "/the/project" }) },
		todos: { ...fakeDollar().todos, list: async () => [{ id: 7, done: false, owner: { id: "ext:hum" } }], get: async ({ id }) => ({ id, title: "T", body: "Kind: fix", refs: [] }) },
		agents: { spawn: async (params) => (spawned.push(params), { id: `a${spawned.length}` }), land: async () => ({}) },
		store: { get: async ({ key }) => (key === "setup" ? null : true), set: async () => ({}) },
	});

	const errors = vi.spyOn(console, "error").mockImplementation(() => {});

	// SAFETY: hum's `on` is overloaded by event; only `show` is read here.
	register(Object.assign(() => ({}), { show }) as never, null, dollar);
	await new Promise((done) => setTimeout(done, 20));

	return { spawned, errors };
};

describe("HU79", () => {
	it("hu79_a_step_agent_starts_in_the_project_folder", async () => {
		const { spawned } = await start(async () => undefined);
		const step = spawned.find((s) => s.todo === 7);

		expect(step?.cwd).toBe("/the/project");
		expect(spawned.every((s) => s.cwd === "/the/project")).toBe(true);
	});

	it("hu79_the_setup_agent_starts_in_the_project_folder", async () => {
		const { spawned } = await start(async () => undefined);

		expect(spawned.some((s) => s.visibility === "shown" && s.cwd === "/the/project")).toBe(true);
	});
});

describe("HU80", () => {
	it("hu80_the_manifest_grants_the_panel_capability", () => {
		expect(JSON.parse(read("rup-extension.json")).uses).toContain("panel");
	});

	it("hu80_restore_draws_its_panel_and_queues_the_owned_todos", async () => {
		const drawn: unknown[] = [];
		const { spawned } = await start(async () => void drawn.push(1));

		expect(drawn.length).toBeGreaterThan(0);
		expect(spawned.some((s) => s.todo === 7)).toBe(true);
	});

	it("hu80_a_refused_panel_leaves_no_owned_todo_unqueued", async () => {
		const { spawned } = await start(async () => {
			throw new Error("hum is not granted the panel capability");
		});

		expect(spawned.some((s) => s.todo === 7)).toBe(true);
	});
});

