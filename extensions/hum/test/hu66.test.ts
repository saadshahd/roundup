import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { createRuns, type Host, type Library } from "../src/run.ts";
import { Kind } from "../src/schema.ts";
import { landedIn, rowsOf } from "./panel.ts";

const feature = Kind.parse(JSON.parse(readFileSync(new URL("../defaults/kinds/feature.json", import.meta.url), "utf8")));

/** `feature` cut to reviewing, the owner's review, fixing and merging. */
const loop = Kind.parse({
	...feature,
	machine: {
		id: "loop",
		version: "1",
		initial: "reviewing",
		states: {
			reviewing: { invoke: { src: "review", onError: { target: "stuck" } }, on: { approve: { target: "merging" }, "needs-owner": { target: "owner-review" } } },
			"owner-review": feature.machine.states["owner-review"],
			fixing: { invoke: { src: "fix", onDone: { target: "reviewing" }, onError: { target: "stuck" } } },
			merging: { on: { merged: { target: "done" } } },
			stuck: { tags: ["stuck"] },
			done: { type: "final" },
		},
	},
});

const library: Library = { kinds: { loop }, roles: { review: "REVIEW", fix: "FIX" } };

const setup = (over: { land?: string; requiresPr?: boolean; patches?: string[]; push?: "fails" | "ok" } = {}) => {
	const calls: string[] = [];
	const asks: { text: string; choices: readonly string[] }[] = [];
	const panels: Panel[] = [];
	const patches = [...(over.patches ?? ["p"])];

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body: "Kind: loop", refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 1, runCap: 99 }),
		spawn: async () => ({ id: "agent-1" }),
		ask: async (params) => void asks.push(params),
		send: async () => undefined,
		has: async () => false,
		complete: async (id) => void calls.push(`complete ${id}`),
		handToUser: async () => undefined,
		openPr: async (change) => {
			calls.push(`open ${change.branch}->${change.base}`);

			return { number: 7 };
		},
		armAutoMerge: async (number) => void calls.push(`arm ${number}`),
		land: async (agent) => {
			calls.push(`land ${agent}`);

			return over.land === undefined ? { merged: true } : { refused: over.land };
		},
		base: async () => "main",
		requiresPr: async () => over.requiresPr ?? false,
		pushBase: over.push === undefined ? undefined : async (base) => {
			calls.push(`push-base ${base}`);

			if (over.push === "fails") throw new Error("the remote refused the push");
		},
		show: async (panel) => void panels.push(panel),
		push: async (branch) => void calls.push(`push ${branch}`),
		linkPr: async (id, number) => void calls.push(`link ${id} #${number}`),
		patchId: async () => patches.length > 1 ? patches.shift() : patches[0],
	};

	return { runs: createRuns(host, library), calls, asks, panels };
};

const approvedReview = async (t: ReturnType<typeof setup>) => {
	await t.runs.owned(1);
	await t.runs.reported({ agent: "agent-1", event: "approve" });
};

describe("HU66", () => {
	it("hu66_a_cleared_change_lands_through_landing", async () => {
		const t = setup();

		await approvedReview(t);

		expect(t.calls).toEqual(["land agent-1", "complete 1"]);
	});

	it("hu66_a_required_pull_request_opens_and_arms", async () => {
		const t = setup({ requiresPr: true });

		await approvedReview(t);

		expect(t.calls).toEqual(["push hum/1", "open hum/1->main", "arm 7", "link 1 #7"]);
		expect(t.asks).toHaveLength(1);
		expect(t.asks[0]?.text).toContain("#7");
		expect(t.asks[0]?.choices).toEqual(["Run again", "Stop"]);
	});

	it("hu66_a_conflict_asks_the_user", async () => {
		const t = setup({ land: "landing_conflict: src/a.ts, src/b.ts" });

		await approvedReview(t);

		expect(t.calls).toEqual(["land agent-1"]);
		expect(t.asks[0]?.text).toContain("src/a.ts, src/b.ts");
		expect(t.asks[0]?.choices).toEqual(["Run again", "Stop"]);
	});

	it("hu66_an_approval_holds_across_a_rebase", async () => {
		const held = setup({ patches: ["p", "p"] });

		await held.runs.owned(1);
		await held.runs.reported({ agent: "agent-1", event: "needs-owner" });
		await held.runs.answered(1, { choice: "Approve" });

		expect(held.calls).toEqual(["land agent-1", "complete 1"]);
		expect(held.asks).toHaveLength(1);

		const changed = setup({ patches: ["p", "q"] });

		await changed.runs.owned(1);
		await changed.runs.reported({ agent: "agent-1", event: "needs-owner" });
		await changed.runs.answered(1, { choice: "Approve" });

		expect(changed.calls).toEqual([]);
		expect(changed.asks).toHaveLength(2);
	});

	it("hu66_a_landing_is_pushed_to_the_remote_base", async () => {
		const t = setup({ push: "ok" });

		await approvedReview(t);

		expect(t.calls).toEqual(["land agent-1", "push-base main", "complete 1"]);
	});

	it("hu66_an_unpushed_landing_says_so_and_asks", async () => {
		const t = setup({ push: "fails" });

		await approvedReview(t);

		expect(t.calls).toEqual(["land agent-1", "push-base main"]);
		expect(t.asks.at(-1)?.choices).toEqual(["Push again", "Stop"]);
		expect(rowsOf(t.panels.at(-1)).map((row) => row.chip)).toEqual(["landed locally, not pushed: the remote refused the push"]);
	});

	it("hu90_the_head_counts_only_pushed_landings", async () => {
		const t = setup({ push: "fails" });

		await approvedReview(t);

		expect(landedIn(t.panels.at(-1))).toBe(0);
	});
});
