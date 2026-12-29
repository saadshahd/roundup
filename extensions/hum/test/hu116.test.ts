import { describe, expect, it } from "vitest";
import { register } from "../src/index.ts";
import { createIntake, type Intake } from "../src/intake.ts";
import { type Dollar, fakeDollar } from "./dollar.ts";

const url = (number: number) => `https://github.com/o/r/issues/${number}`;

const intake = () => {
	const filed: string[] = [];
	let kept: Intake | undefined;

	const issues = [114, 111, 107, 68].map((number) => ({ number, title: `Issue ${number}`, body: "x", url: url(number), author: { login: "owner", is_bot: false } }));

	const todos = [
		{ id: 107, body: `${url(114)}\n\nKind: feature` },
		{ id: 106, body: `${url(111)}` },
		{ id: 105, body: `${url(107)}\n\nmore` },
		{ id: 104, body: `${url(68)}\n\nKind: feature` },
	];

	const built = createIntake({
		gh: async (args) => (args[0] === "api" ? "owner\n" : JSON.stringify(issues)),
		enabled: async () => true,
		readyLabel: "hum:ready",
		ownerLogins: [],
		load: async () => kept,
		save: async (state) => void (kept = structuredClone(state)),
		file: async ({ title }) => filed.push(title) + 109,
		answer: async () => undefined,
		earlier: async () => todos,
	});

	return { filed, built, links: () => kept?.links };
};

describe("HU116", () => {
	it("hu116_a_todo_that_links_the_issue_in_its_body_is_the_existing_one", async () => {
		const { filed, built, links } = intake();

		await built.poll();
		await built.poll();

		expect(filed).toEqual([]);
		expect(Object.values(links() ?? {}).map((link) => [link.issue, link.todo])).toEqual([
			[114, 107],
			[111, 106],
			[107, 105],
			[68, 104],
		]);
	});

	it("hu116_a_kind_line_in_the_body_starts_that_kind", async () => {
		const asks: string[] = [];
		const spawns: { todo?: number }[] = [];

		const $ = fakeDollar({
			todos: { delete: async () => ({}), list: async () => [], get: async ({ id }: { id: number }) => ({ id, title: "from an issue", body: "https://github.com/o/r/issues/9\n\nKind: docs", refs: [] }), comments: async () => [], ask: async ({ text }: { text: string }) => ({ n: asks.push(text) }), answer: async () => ({}), complete: async () => ({}), setBlockers: async () => ({}), comment: async () => ({}), assign: async () => ({}), create: async () => ({ id: 0 }), update: async () => ({}) },
			agents: { spawn: async (params: { todo?: number }) => ({ id: `agent-${spawns.push(params)}` }), land: async () => ({}) },
			settings: { get: async () => ({ todosAtOnce: 2, runCap: 8, defaultKind: "Ask" }), set: async () => ({}) },
		});

		const hooks: Record<string, (dollar: Dollar, frame: { id: number; event: string }) => Promise<void>> = {};

		// SAFETY: the fake keeps each hook by event name, and "todo" is the only one sent.
		const on = ((event: string, given: (typeof hooks)[string]) => {
			hooks[event] = given;

			return {};
		}) as Parameters<typeof register>[0];

		on.show = async () => undefined;
		register(on, null, $);
		await hooks.todo?.($, { id: 9, event: "owned" });

		expect(asks).toEqual([]);
		expect(spawns).toHaveLength(1);
	});
});
