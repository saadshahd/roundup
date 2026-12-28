import { describe, expect, it } from "vitest";
import type { Saved } from "../src/saved.ts";
import { kindOf } from "../src/type.ts";
import { setup } from "./pr.ts";
import { change, draftFirst, findOut } from "./type-fixtures.ts";

const kinds = { Change: kindOf(change), "Draft first": kindOf(draftFirst), "Find out": kindOf(findOut) };

const versions = { "Change@1": kinds.Change, "Draft first@1": kinds["Draft first"], "Find out@1": kinds["Find out"] };

const stuck = (extra: Partial<NonNullable<Saved["run"]>>): Saved => ({ run: { kind: "Change", version: 1, state: "build", talks: true, log: ["run"], fixRuns: [], branch: "hum/1", pick: { by: "hum", why: "It reads like a change." }, held: "stuck", why: "the Agent ended", ...extra }, ask: { text: "Stuck.", choices: ["Restart", "Stop"], cap: undefined } });

const pickOf = (t: ReturnType<typeof setup>) => Object.values(t.panel()?.elements ?? {}).find((element) => element.kind === "segments");

describe("HU223", () => {
	it("hu223_a_stuck_or_failed_end_turns_the_pick_off", async () => {
		const t = setup({ kinds, versions, body: "", owned: [1], saved: { 1: stuck({}) } });

		await t.runs.restore();
		await t.runs.answered(1, { choice: "Find out" });

		expect(pickOf(t)).toMatchObject({ off: true });
		expect(t.store.get(1)?.run).toMatchObject({ kind: "Change" });
		expect(t.spawns).toHaveLength(0);
	});

	it("hu223_a_stuck_todo_still_going_keeps_the_pick", async () => {
		const t = setup({ kinds, versions, body: "", owned: [1], saved: { 1: stuck({ agent: "agent-0" }) } });

		await t.runs.restore();

		expect(pickOf(t)).toMatchObject({ off: false });
	});
});
