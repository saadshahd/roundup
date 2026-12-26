import { describe, expect, it, vi } from "vitest";
import { createRuns, type Host } from "../src/run.ts";
import { Kind } from "../src/schema.ts";
import { fakeDollar, hostIn } from "./dollar.ts";
import docs from "../defaults/kinds/docs.json" with { type: "json" };
import { report } from "./report.ts";

const kind = structuredClone(docs);

kind.machine.states.building.invoke.onDone = { target: "fixing" };

kind.machine.states.fixing.invoke.onDone = { target: "fixing" };

describe("HU123", () => {
	it("hu123_the_old_agent_is_stopped_before_the_next_starts", async () => {
		const calls: string[] = [];
		let n = 0;
		let stopping: Promise<void> | undefined;

		const host: Host = {
			todo: async (id) => ({ id, title: `Todo ${id}`, body: "Kind: docs", refs: [] }),
			pad: async () => "",
			comments: async () => [],
			settings: async () => ({ todosAtOnce: 1, runCap: 99 }),
			spawn: async () => (calls.push("spawn"), { id: `agent-${++n}` }),
			stop: async (agent) => {
				stopping = new Promise((resolve) => setTimeout(resolve, 5)).then(() => void calls.push(`stop ${agent}`));
				await stopping;
			},
			ask: async () => undefined,
			send: async () => undefined,
			complete: async () => undefined,
			handToUser: async () => undefined,
			openPr: async () => ({ number: 1 }),
			armAutoMerge: async () => undefined,
			has: async () => true,
		};

		const runs = createRuns(host, { kinds: { docs: Kind.parse(kind) }, roles: {} });

		await runs.owned(1);
		await report(runs, "agent-1");

		expect(calls).toEqual(["spawn", "stop agent-1", "spawn"]);
	});

	it("hu123_the_host_stops_an_agent", async () => {
		const stop = vi.fn(async () => ({}));
		const host = hostOf(stop);

		await host.stop?.("agent-9");

		expect(stop).toHaveBeenCalledWith({ id: "agent-9" });
	});
});

const hostOf = (stop: () => Promise<object>) => {
	const base = fakeDollar();

	return hostIn("/project", fakeDollar({ agents: { ...base.agents, stop } }));
};
