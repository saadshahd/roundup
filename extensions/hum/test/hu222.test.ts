import { describe, expect, it } from "vitest";
import type { HistoryAsk } from "../../../packages/contracts/generated/history/HistoryAsk";
import { createLearn, type Looked } from "../src/learn.ts";
import { createTypes, type Store } from "../src/types.ts";
import type { Type } from "../src/type.ts";
import { draftFirst } from "./type-fixtures.ts";

const ask = (n: number): HistoryAsk => ({ id: `o${n}`, engine: "claude", start: 0, end: 1, title: `Ask ${n}`, from: "", marks: [{ kind: "draft", at: 10 }, { kind: "issue", at: 20, number: 1000 + n }, { kind: "reply", at: 2500 }] });

const world = async (outside: HistoryAsk[]) => {
	const kept = new Map<string, object>();
	const store: Store = { get: async ({ key }) => kept.get(key) ?? null, set: async ({ key, value }) => kept.set(key, value) && {} };
	const types = createTypes(store);
	let looked: Looked = { cases: {}, out: {}, ended: 7 };

	await types.save(draftFirst);

	const learn = createLearn({
		load: async () => looked,
		save: async (state: Looked) => void (looked = structuredClone(state)),
		types: async () => Promise.all((await types.all()).map(async (type) => ({ type, version: (await types.newest(type.name))?.version ?? 0 }))),
		marks: async () => undefined,
		outside: async () => outside,
		github: async () => ({ prs: new Map([[2001, { number: 2001, createdAt: 2000, mergedAt: 3000, approved: true, sentBack: 0, folders: ["extensions"], title: undefined }]]), issues: new Map([[1001, [2001]], [1002, [2001]], [1003, [2001]], [1004, [2001]], [1005, [2001]]]) }),
		add: (type: Type) => types.save(type).then(() => undefined),
		undo: (name: string) => types.undo(name),
		inFlight: async () => [],
		tooLittle: async () => false,
		now: () => 5,
	});

	return { learn, looked: () => looked };
};

describe("hu222_look_again_with_nothing_to_propose_restarts_the_count", () => {
	it("sets the count of ended Todos back to 0 and stamps the fit", async () => {
		const w = await world([]);

		await w.learn.again();

		expect(w.looked().ended).toBe(0);
		expect(w.looked().fit).toBe(5);
	});
});

describe("hu222_look_again_with_a_proposal_keeps_the_count", () => {
	it("leaves the count as it was", async () => {
		const w = await world([1, 2, 3, 4, 5].map(ask));

		await w.learn.again();

		expect(await w.learn.proposal()).toBeDefined();
		expect(w.looked().ended).toBe(7);
		expect(w.looked().fit).toBeUndefined();
	});
});
