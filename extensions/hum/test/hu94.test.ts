import { describe, expect, it } from "vitest";
import { register } from "../src/index.ts";
import { type Dollar, fakeDollar } from "./dollar.ts";

type Frame = { readonly id: number; readonly event: string; readonly answer?: string | null };

type Hook = (dollar: Dollar, frame: Frame) => Promise<void>;

const hum = () => {
	const hooks: Record<string, Hook> = {};
	const asks: string[] = [];
	const spawns: { todo?: number }[] = [];

	const $ = fakeDollar({
		todos: { delete: async () => ({}), list: async () => [], get: async ({ id }: { id: number }) => ({ id, title: "talk to me", body: "", refs: [] }), comments: async () => [], ask: async ({ text }: { text: string }) => ({ n: asks.push(text) }), answer: async () => ({}), complete: async () => ({}), setBlockers: async () => ({}), comment: async () => ({}), assign: async () => ({}), create: async () => ({ id: 0 }), update: async () => ({}) },
		agents: { spawn: async (params: { todo?: number }) => ({ id: `agent-${spawns.push(params)}` }), land: async () => ({}) },
		settings: { get: async () => ({ todosAtOnce: 2, runCap: 8, defaultKind: "Ask" }), set: async () => ({}) },
	});

	// SAFETY: the fake keeps each hook by event name, and "todo" is the only one sent.
	const on = ((event: string, hook: Hook) => {
		hooks[event] = hook;

		return {};
	}) as Parameters<typeof register>[0];

	on.show = async () => undefined;

	register(on, null, $);

	return { asks, spawns, send: (frame: Frame) => hooks.todo?.($, frame) ?? Promise.reject(new Error("no todo hook")) };
};

const QUESTION = "Which kind of work is this?";

describe("HU94", () => {
	it("hu94_one_kind_answer_starts_the_kind", async () => {
		const { asks, spawns, send } = hum();

		await send({ id: 249, event: "owned" });
		await send({ id: 249, event: "answered", answer: "docs" });

		expect(asks).toEqual([QUESTION]);
		expect(spawns).toHaveLength(1);
	});

	it("hu94_a_handback_after_the_answer_asks_nothing", async () => {
		const { asks, spawns, send } = hum();

		await send({ id: 249, event: "owned" });
		await send({ id: 249, event: "answered", answer: "docs" });
		await send({ id: 249, event: "owned" });

		expect(asks).toEqual([QUESTION]);
		expect(spawns).toHaveLength(1);
	});

	it("hu94_an_answer_without_a_kind_asks_again", async () => {
		const { asks, spawns, send } = hum();

		await send({ id: 249, event: "owned" });
		await send({ id: 249, event: "answered", answer: "whatever you think" });

		expect(asks).toEqual([QUESTION, QUESTION]);
		expect(spawns).toHaveLength(0);
	});
});
