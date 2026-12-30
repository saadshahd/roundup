import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { createRuns, type Host, type Library, type StepSpawn } from "../src/run.ts";
import { Kind } from "../src/schema.ts";

const read = (file: string) => readFileSync(new URL(`../${file}`, import.meta.url), "utf8");

const library: Library = {
	kinds: { feature: Kind.parse(JSON.parse(read("defaults/kinds/feature.json"))) },
	roles: { ideate: "IDEATE", plan: "PLAN", build: "BUILD", review: "REVIEW" },
	skills: { plan: ["hope:intent", "hope:shape"] },
};

const CLEAR = "Kind: feature\n\n## Outcome\nA hum row says why it waits.\n\n## Done when\nThe row's chip names the cause.";

const fakeHost = (body = "Kind: feature") => {
	const spawns: StepSpawn[] = [];
	const asks: { text: string; choices: readonly string[] }[] = [];

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body, refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 2, runCap: 8 }),
		spawn: async (params) => {
			spawns.push(params);

			return { id: `agent-${spawns.length}` };
		},
		ask: async ({ text, choices }) => void asks.push({ text, choices }),
		send: async () => undefined,
		has: async () => false,
		complete: async () => undefined,
		handToUser: async () => undefined,
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => undefined,
	};

	return { host, spawns, asks };
};

const planning = async () => {
	const fake = fakeHost();
	const runs = createRuns(fake.host, library);

	await runs.step({ todo: 1, step: "opening", branch: "hum/1" });

	return { ...fake, runs };
};

describe("HU62", () => {
	it("hu62_the_prompt_names_the_states_events_and_the_command", async () => {
		const { spawns } = await planning();
		const prompt = spawns[0]?.prompt ?? "";

		for (const event of ["plan-ready", "needs-split", "plan-blocked"]) expect(prompt).toContain(`rup hum step-ended --event ${event}`);

		expect(prompt).toContain("the plan is complete");
	});

	it("hu62_a_reported_event_moves_the_machine", async () => {
		const { runs, spawns } = await planning();

		expect(await runs.reported({ agent: "agent-1", event: "plan-ready" })).toEqual({ done: true });
		expect(spawns).toHaveLength(2);
		expect(spawns[1]?.prompt).toContain("BUILD");
	});

	it("hu62_an_event_the_state_does_not_take_is_refused", async () => {
		const { runs, spawns } = await planning();
		const refused = await runs.reported({ agent: "agent-1", event: "approve" });

		expect(refused).toEqual({ deny: expect.stringContaining("plan-ready, needs-split, plan-blocked") });
		expect(spawns).toHaveLength(1);
	});

	it("hu62_a_report_from_another_agent_changes_nothing", async () => {
		const { runs, spawns } = await planning();

		expect(await runs.reported({ agent: "stranger", event: "plan-ready" })).toHaveProperty("deny");
		expect(spawns).toHaveLength(1);
		expect(await runs.reported({ agent: "agent-1", event: "plan-ready" })).toEqual({ done: true });
	});

	it("hu62_an_unreported_end_asks_the_user", async () => {
		const fake = fakeHost(CLEAR);
		const runs = createRuns(fake.host, library);
		const { spawns, asks } = fake;

		await runs.owned(1);
		await runs.ended("agent-1", "done");

		expect(asks).toEqual([{ text: "The Agent of planning stopped without reporting how the step went.", choices: ["plan-ready", "needs-split", "plan-blocked", "Run again", "Stop"] }]);

		await runs.answered(1, { choice: "plan-ready" });

		expect(spawns).toHaveLength(2);
		expect(spawns[1]?.prompt).toContain("BUILD");
	});

	it("hu62_an_always_state_starts_no_agent", async () => {
		const here = fakeHost();

		await createRuns(here.host, library).owned(1);

		expect(here.spawns).toHaveLength(1);
		expect(here.spawns[0]?.prompt).toContain("IDEATE");

		const ci = await planning();

		expect(ci.spawns).toHaveLength(1);
		expect(ci.spawns[0]?.prompt).toContain("PLAN");
	});

	it("hu62_the_prompt_names_the_roles_skills", async () => {
		const { spawns } = await planning();

		expect(spawns[0]?.prompt).toContain("`hope:intent`, `hope:shape`");
	});

	it("hu62_a_report_keeps_its_check", async () => {
		const { runs } = await planning();

		await runs.reported({ agent: "agent-1", event: "plan-ready", check: "pnpm test" });

		expect(runs.check(1)).toBe("pnpm test");
	});

	it("hu205_step_ended_carries_note_issue_and_file", async () => {
		const { runs, spawns } = await planning();

		await runs.reported({ agent: "agent-1", event: "plan-ready", note: "Two parts", issue: "12", file: ".git/hum/draft.md" });

		const prompt = spawns.at(-1)?.prompt ?? "";

		expect(prompt).toContain("Two parts");
		expect(prompt).toContain("Issue 12.");
		expect(prompt).toContain("File .git/hum/draft.md.");
	});

	it("hu205_the_note_is_limited_to_1000", async () => {
		const { runs } = await planning();

		expect(await runs.reported({ agent: "agent-1", event: "plan-ready", note: "x".repeat(1001) })).toHaveProperty("deny");
		expect(await runs.reported({ agent: "agent-1", event: "plan-ready", note: "x".repeat(1000) })).toEqual({ done: true });
	});
});
