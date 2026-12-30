import { describe, expect, it } from "vitest";
import { Kind } from "../src/schema.ts";
import { kindOf } from "../src/type.ts";
import { setup } from "./pr.ts";
import { report } from "./report.ts";
import { change, draftFirst, findOut } from "./type-fixtures.ts";

const limbo = Kind.parse({ ...kindOf(change), machine: { id: "limbo", version: "1", initial: "building", states: { building: { invoke: { src: "build", onDone: { target: "limbo" }, onError: { target: "stuck" } } }, limbo: {}, stuck: { tags: ["stuck"] }, done: { type: "final" } } } });

const kinds = { Change: limbo, "Draft first": kindOf(draftFirst), "Find out": kindOf(findOut) };

const versions = { "Change@1": limbo, "Draft first@1": kinds["Draft first"], "Find out@1": kinds["Find out"] };

const pickOf = (t: ReturnType<typeof setup>) => Object.values(t.panel()?.elements ?? {}).find((element) => element.kind === "segments");

const unmoved = async () => {
	const t = setup({ kinds, versions, body: "", owned: [1] });

	await t.runs.owned(1);
	await t.runs.answered(1, { choice: "Change" });
	await report(t.runs, "agent-1");

	return t;
};

describe("HU226", () => {
	it("hu226_an_unmoved_todo_has_the_pick_off", async () => {
		const t = await unmoved();

		expect(pickOf(t)).toMatchObject({ off: true });
	});

	it("hu226_an_unmoved_todo_refuses_a_direct_type_answer", async () => {
		const t = await unmoved();
		const spawned = t.spawns.length;

		await t.runs.reply(1, { choice: "Find out" });

		expect(pickOf(t)).toMatchObject({ value: "wait-1-type-Change", off: true });
		expect(t.spawns).toHaveLength(spawned);
	});
});
