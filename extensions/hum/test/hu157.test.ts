import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import type { PathStep } from "../../../packages/contracts/generated/extension_board/PathStep";
import { pathOf as pathFor, stepOf } from "../src/path.ts";
import { createRuns, type Host } from "../src/run.ts";
import { Kind } from "../src/schema.ts";
import { frame, setup } from "./pr.ts";
import { report } from "./report.ts";

const json = (name: string) => JSON.parse(readFileSync(new URL(`../defaults/kinds/${name}.json`, import.meta.url), "utf8"));

const rig = (kinds: Record<string, Kind>, body = "Kind: docs", over: Partial<Host> = {}) => {
	const panels: Panel[] = [];
	let n = 0;

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body, refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 2, runCap: 99 }),
		spawn: async () => ({ id: `agent-${++n}` }),
		ask: async () => undefined,
		send: async () => undefined,
		show: async (panel) => void panels.push(panel),
		complete: async () => undefined,
		handToUser: async () => undefined,
		openPr: async () => ({ number: 7 }),
		armAutoMerge: async () => undefined,
		has: async () => true,
		...over,
	};

	return { panels, runs: createRuns(host, { kinds, roles: {} }) };
};

const pathOf = (panels: Panel[], id = 1): PathStep[] => {
	const element = panels.at(-1)?.elements[`wait-${id}-path`];

	return element?.kind === "path" ? element.steps : [];
};

const names = (steps: PathStep[]) => steps.map((step) => step.name);

describe("HU157", () => {
	it("hu157_the_path_reads_the_kinds_file", async () => {
		const { panels, runs } = rig({ docs: Kind.parse(json("docs")), fix: Kind.parse(json("fix")) });

		await runs.owned(1);

		expect(pathOf(panels)[0]).toMatchObject({ name: "Asked", mark: "done" });
		expect(names(pathOf(panels))).toEqual(["Asked", "Build", "Checks", "Merge"]);
		expect(pathOf(panels).map((step) => step.mark)).toEqual(["done", "now", "next", "next"]);
	});

	it("hu157_a_projects_own_kind_has_its_own_steps", async () => {
		const own = json("docs");

		own.machine.states.merging.on.merged = { target: "celebrating" };
		own.machine.states.celebrating = { invoke: { src: "announce", onDone: { target: "done" }, onError: { target: "stuck" } } };

		const { panels, runs } = rig({ docs: Kind.parse(own) });

		await runs.owned(1);

		expect(names(pathOf(panels))).toContain("Celebrating");
	});

	it("hu157_a_step_with_an_agent_opens_it", async () => {
		const { panels, runs } = rig({ docs: Kind.parse(json("docs")) });

		await runs.owned(1);

		const steps = pathOf(panels);

		expect(steps.find((step) => step.name === "Build")?.action?.open?.agent).toBe("agent-1");
		expect(steps.find((step) => step.name === "Merge")?.action).toBeUndefined();
	});

	it("hu157_a_fix_run_shows_on_build", async () => {
		const docs = json("docs");

		docs.machine.states.building.invoke.onDone = { target: "fixing" };

		const { panels, runs } = rig({ docs: Kind.parse(docs) });

		await runs.owned(1);
		await report(runs, "agent-1");

		const build = pathOf(panels).find((step) => step.name === "Build");

		expect(build?.note).toMatch(/^Sent back once/);
		expect(names(pathOf(panels)).filter((name) => name === "Build")).toHaveLength(1);
	});

	it("hu157_the_pr_link_and_note_stand_on_merge", async () => {
		const t = setup();

		await t.follow();

		const standing = async (over: Parameters<typeof frame>[0]) => {
			await t.runs.pr(1, frame({ number: 7, state: "waiting", ...over }));

			return pathOf(t.panels).find((step) => step.name === "Merge");
		};

		expect(await standing({ running: ["build"] })).toMatchObject({ link: { url: "https://github.com/o/r/pull/7" }, note: "Waits for GitHub's checks" });
		expect((await standing({ running: [], passed: ["build"] }))?.note).toBe("Waits for a review on GitHub");
		expect((await standing({ running: [], passed: ["build"], approved: true }))?.note).toBe("Waits for GitHub to merge it");
	});

	it("hu157_only_working_states_are_steps", async () => {
		const t = setup();

		await t.follow();

		const steps = pathOf(t.panels);

		expect(names(steps)).toEqual(["Asked", "Review", "Merge"]);
		expect(steps.map((step) => step.mark)).toEqual(["done", "done", "now"]);
		expect(names(steps)).not.toContain("Stuck");
	});

	it("hu157_steps_ahead_follow_the_success_path", () => {
		const kind = Kind.parse(json("docs"));
		const steps = pathFor({ todo: 1, kind, held: { kind, state: "building" }, state: "building", done: false, turn: "agent", question: undefined, link: undefined });

		expect(steps.map((step) => [step.name, step.mark])).toEqual([["Asked", "done"], ["Build", "now"], ["Checks", "next"], ["Merge", "next"]]);
	});

	it("hu157_neighbours_with_one_name_merge", () => {
		const kind = Kind.parse(json("docs"));
		const steps = pathFor({ todo: 1, kind, held: { kind, state: "fixing", taken: [["building", "fixing"]] }, state: "fixing", done: false, turn: "agent", question: undefined, link: undefined });

		expect(names(steps).filter((name) => name === "Build")).toHaveLength(1);
		expect(names(steps)).toEqual(["Asked", "Build", "Checks", "Merge"]);
	});

	it("hu157_a_question_shows_on_its_step", () => {
		const kind = Kind.parse(json("docs"));
		const steps = pathFor({ todo: 1, kind, held: { kind, state: "asking", taken: [["building", "asking"]] }, state: "asking", done: false, turn: "you", question: "Which file?", link: undefined });

		expect(steps.find((step) => step.mark === "now-yours")).toMatchObject({ name: "Build", note: "Which file?" });
		expect(steps.map((step) => step.name)).not.toContain("Asking");
	});

	it("hu157_step_names", () => {
		const kind = Kind.parse(json("docs"));
		const own = Kind.parse({ ...json("docs"), machine: { ...json("docs").machine, states: { ...json("docs").machine.states, polishing: { invoke: { src: "polish", onDone: { target: "checking" }, onError: { target: "stuck" } } } } } });

		expect(["building", "checking", "merging"].map((state) => stepOf(kind, state))).toEqual(["Build", "Checks", "Merge"]);
		expect(stepOf(own, "polishing")).toBe("Polishing");
		expect(["asking", "stuck", "done"].map((state) => stepOf(kind, state))).toEqual([undefined, undefined, undefined]);
	});
});
