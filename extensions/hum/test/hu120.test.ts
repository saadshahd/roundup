import { describe, expect, it } from "vitest";
import { register } from "../src/index.ts";
import manifest from "../rup-extension.json" with { type: "json" };
import { type Dollar, fakeDollar } from "./dollar.ts";

type Frame = { readonly id?: number; readonly agent?: string; readonly event: string };

type Hook = (dollar: Dollar, frame: Frame) => Promise<void>;

const QUESTION = "Which kind of work is this?";

const hum = (defaultKind: string, written?: string) => {
	const hooks: Record<string, Hook> = {};
	const asks: string[] = [];
	const choices: string[][] = [];
	const spawns: { prompt: string }[] = [];
	let body = "";

	const $ = fakeDollar({
		todos: { delete: async () => ({}), list: async () => [], get: async ({ id }: { id: number }) => ({ id, title: "the login page 500s", body, refs: [] }), comments: async () => [], ask: async ({ text, choices: c }: { text: string; choices?: readonly string[] }) => (choices.push([...(c ?? [])]), { n: asks.push(text) }), answer: async () => ({}), complete: async () => ({}), setBlockers: async () => ({}), comment: async () => ({}), assign: async () => ({}), create: async () => ({ id: 0 }), update: async () => ({}) },
		agents: { spawn: async (params: { prompt: string }) => ({ id: `agent-${spawns.push(params)}` }), land: async () => ({}) },
		settings: { get: async () => ({ todosAtOnce: 2, runCap: 8, defaultKind }), set: async () => ({}) },
	});

	// SAFETY: the fake keeps each hook by event name, and "todo" and "agent" are the only ones sent.
	const on = ((event: string, hook: Hook) => {
		hooks[event] = hook;

		return {};
	}) as Parameters<typeof register>[0];

	on.show = async () => undefined;
	register(on, null, $);

	const send = (event: string, frame: Frame) => hooks[event]?.($, frame) ?? Promise.reject(new Error(`no ${event} hook`));

	return {
		asks,
		choices,
		spawns,
		own: () => send("todo", { id: 7, event: "owned" }),
		agentEnds: () => {
			body = written ?? "";

			return send("agent", { agent: "agent-1", event: "idle" });
		},
	};
};

describe("HU120", () => {
	it("hu120_default_kind_offers_infer_first_and_defaults_to_it", () => {
		const setting = manifest.settings.find((s) => s.name === "defaultKind");
		const command = manifest.commands.find((c) => c.name === "default-kind");
		const all = ["Infer", "Ask", "check", "docs", "feature", "fix", "hotfix"];

		expect(setting?.default).toBe("Infer");
		expect(setting?.choices).toEqual(all);
		expect(command?.args.flatMap((a) => ("options" in a ? a.options : []))).toEqual(all);
	});

	it("hu120_infer_asks_no_kind_question_and_starts_the_agent_named_kind", async () => {
		const h = hum("Infer", "Kind: fix");

		await h.own();

		expect(h.asks).toEqual([]);
		expect(h.spawns).toHaveLength(1);
		expect(h.spawns[0]?.prompt).toContain("the login page 500s");
		expect(h.spawns[0]?.prompt).toContain("hotfix");

		await h.agentEnds();

		expect(h.asks).toEqual([]);
		expect(h.spawns).toHaveLength(2);
	});

	it("hu120_infer_without_a_valid_kind_asks_once", async () => {
		const h = hum("Infer", "Kind: nonsense");

		await h.own();
		await h.agentEnds();

		expect(h.asks).toEqual([QUESTION]);
		expect(h.spawns).toHaveLength(1);
	});

	it("hu120_ask_still_asks", async () => {
		const h = hum("Ask");

		await h.own();

		expect(h.asks).toEqual([QUESTION]);
		expect(h.spawns).toHaveLength(0);
	});

	it("hu120_the_kind_question_lists_every_kind", async () => {
		const h = hum("Ask");

		await h.own();

		expect(h.choices[0]).toEqual(expect.arrayContaining(["docs", "hotfix", "feature", "fix", "check"]));
	});
});
