import { readFileSync } from "node:fs";
import { describe, expect, it, vi } from "vitest";
import { register } from "../src/index.ts";
import { SETUP_STEPS } from "../src/setup.ts";
import { type Dollar, fakeDollar } from "./dollar.ts";

type Spawn = Parameters<ReturnType<typeof fakeDollar>["agents"]["spawn"]>[0];

const manifest = JSON.parse(readFileSync(new URL("../rup-extension.json", import.meta.url), "utf8"));

const start = async (recorded: boolean) => {
	vi.stubEnv("GITHUB_RUN_ID", undefined);
	const saved: unknown[] = [];
	const kept = new Map<string, unknown>(recorded ? [["setup", true]] : []);
	const spawned: Spawn[] = [];
	const actions = new Map<string, (dollar: Dollar | undefined, frame?: { args: { value?: string } }) => Promise<void>>();

	const hooked = (event: string, spec: { name: string }, hook: (dollar: Dollar | undefined, frame?: { args: { value?: string } }) => Promise<void>) => {
		if (event === "action") actions.set(spec.name, hook);

		return {};
	};

	const dollar = fakeDollar({
		store: { get: async ({ key }) => (kept.has(key) ? true : null), set: async ({ key, value }) => (kept.set(key, value), {}) },
		settings: { get: async () => ({ todosAtOnce: 1, runCap: 8 }), set: async (p) => (saved.push(p), {}) },
		agents: { spawn: async (params) => (spawned.push(params), { id: "setup" }), land: async () => ({}) },
	});

	// SAFETY: hum's `on` is overloaded by event; this one records the action hooks, the only ones the test reads.
	register(Object.assign(hooked, { show: async () => undefined }) as never, null, dollar);
	await new Promise((done) => setTimeout(done, 0));

	return { kept, spawned, actions, saved };
};

describe("HU73", () => {
	it("hu73_the_first_turn_on_starts_one_setup_agent", async () => {
		const { kept, spawned } = await start(false);

		expect(spawned).toHaveLength(1);
		expect(spawned[0]).toMatchObject({ prompt: SETUP_STEPS, visibility: "shown", cwd: "/project" });
		expect(kept.get("setup")).toBe(true);
	});

	it("hu73_a_set_up_project_starts_no_second_session", async () => {
		const { spawned } = await start(true);

		expect(spawned).toHaveLength(0);
	});

	it("hu73_rup_hum_setup_starts_it_again", async () => {
		const { spawned, actions } = await start(true);

		await actions.get("hum.setup")?.(undefined);

		expect(spawned).toHaveLength(1);
		expect(spawned[0]?.prompt).toBe(SETUP_STEPS);
		expect(manifest.commands.map((c: { name: string }) => c.name)).toEqual(["step-ended", "setup", "runs-on", "default-kind"]);
		expect(manifest.commands[1]).toMatchObject({ name: "setup", args: [] });
	});

	it("hu73_setup_writes_where_hum_runs", async () => {
		const { actions, saved } = await start(true);

		await actions.get("hum.runs-on")?.(undefined, { args: { value: "GitHub CI" } });
		await actions.get("hum.default-kind")?.(undefined, { args: { value: "fix" } });

		expect(saved).toEqual([{ name: "runsOn", value: "GitHub CI" }, { name: "defaultKind", value: "fix" }]);
		expect(SETUP_STEPS).toContain("rup hum runs-on");
		expect(SETUP_STEPS).toMatch(/where hum runs: This Mac or GitHub CI/);
		expect(SETUP_STEPS).toContain("`runsOn`");
		expect(manifest.settings.find((s: { name: string }) => s.name === "runsOn").choices).toEqual(["This Mac", "GitHub CI"]);
	});

	it("hu73_a_public_repo_keeps_this_mac", () => {
		expect(SETUP_STEPS).toMatch(/public repo is refused for CI[^]*keep This Mac/);
		expect(SETUP_STEPS).toContain("rup ci setup");
		expect(SETUP_STEPS).toMatch(/ask the user before you push/);
		expect(SETUP_STEPS).toContain("gh secret set CLAUDE_CODE_OAUTH_TOKEN --repo <owner>/<repo>");
		expect(SETUP_STEPS).toMatch(/Never ask for the token/);
	});

	it("hu73_setup_sets_the_check_and_the_default_kind", () => {
		expect(SETUP_STEPS).not.toContain("rup hum default-kind");
		expect(SETUP_STEPS).toContain('rup project set-worktrees --check "<command>"');
		expect(SETUP_STEPS).not.toContain("rup project get");

		const setting = manifest.settings.find((s: { name: string }) => s.name === "defaultKind");

		expect(setting.default).toBe("Infer");
		expect(setting.choices).toEqual(["Infer", "Ask", "check", "docs", "feature", "fix", "hotfix"]);
	});
});

describe("HU220", () => {
	it("hu220_the_setup_agent_starts_on_sonnet", async () => {
		const first = await start(false);
		const again = await start(true);
		await again.actions.get("hum.setup")?.(undefined);

		for (const spawn of [first.spawned[0], again.spawned[0]]) {
			expect(spawn).toMatchObject({ model: "sonnet" });
			expect(spawn).not.toHaveProperty("engine");
		}
	});
});
