import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { createRuns, type Host, type StepSpawn } from "../src/run.ts";
import { Kind } from "../src/schema.ts";
import { report } from "./report.ts";

const docs = JSON.parse(readFileSync(new URL("../defaults/kinds/docs.json", import.meta.url), "utf8"));

docs.machine.states.building.invoke.onDone = { target: "fixing" };

docs.machine.states.fixing.invoke.onDone = { target: "fixing" };

const setup = () => {
	const spawns: StepSpawn[] = [];
	const panels: Panel[] = [];
	let n = 0;

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body: "Kind: docs", refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 2, runCap: 99 }),
		spawn: async (params) => (spawns.push(params), { id: `agent-${++n}` }),
		ask: async () => undefined,
		send: async () => undefined,
		show: async (panel) => void panels.push(panel),
		complete: async () => undefined,
		handToUser: async () => undefined,
		openPr: async () => ({ number: 1 }),
		armAutoMerge: async () => undefined,
		has: async () => true,
	};

	return { spawns, panels, runs: createRuns(host, { kinds: { docs: Kind.parse(docs) }, roles: {} }) };
};

const tracks = (panel: Panel | undefined) => Object.values(panel?.elements ?? {}).flatMap((element) => (element.kind === "step-track" ? [element] : []));

describe("HU105", () => {
	it("hu105_a_click_on_a_reached_state_opens_that_steps_agent", async () => {
		const { panels, runs } = setup();

		await runs.owned(106);
		await report(runs, "agent-1");

		const [track] = tracks(panels.at(-1));

		const opened = (track?.actions ?? []).flatMap((action) => (action?.open?.agent === undefined ? [] : [action.open.agent]));

		expect(track?.steps).toEqual(["Asked", "Build"]);
		expect(opened).toEqual(["agent-2"]);
	});
});
