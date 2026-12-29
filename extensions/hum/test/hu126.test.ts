import { describe, expect, it } from "vitest";
import { register } from "../src/index.ts";
import { fakeDollar } from "./dollar.ts";

type Hook = (dollar: ReturnType<typeof fakeDollar>, frame: { readonly action?: string; readonly args?: { readonly todo?: number }; readonly inputs?: { readonly title?: string }; readonly text?: string; readonly item?: string | null }) => Promise<void>;

const hum = () => {
	const hooks: Record<string, Hook> = {};
	const made: { title: string }[] = [];
	const assigned: { id: number; owner: { kind: string; id: string } }[] = [];

	const $ = fakeDollar({
		todos: { delete: async () => ({}), list: async () => [], get: async ({ id }) => ({ id, title: "", body: "", refs: [] }), comments: async () => [], ask: async () => ({}), answer: async () => ({}), complete: async () => ({}), setBlockers: async () => ({}), comment: async () => ({}), assign: async (params) => (assigned.push(params), {}), create: async (params) => (made.push(params), { id: 40 + made.length }), update: async () => ({}) },
	});

	// SAFETY: the fake keeps each hook by event name, and only "click" and "ask" are sent.
	const on = ((event: string, hook: Hook) => {
		hooks[event] = hook;

		return {};
	}) as Parameters<typeof register>[0];

	on.show = async () => undefined;
	register(on, null, $);

	return {
		made,
		assigned,
		click: (inputs: Record<string, string>) => hooks.click?.($, { action: "hum.add", args: {}, inputs }),
		ask: (text: string, item: string | null) => hooks.ask?.($, { text, item }),
	};
};

describe("HU126", () => {
	it("hu126_the_add_field_makes_a_todo_hum_owns", async () => {
		const h = hum();

		await h.click({ title: "  Fix the login page  " });

		expect(h.made).toMatchObject([{ title: "Fix the login page" }]);
		expect(h.assigned).toMatchObject([{ id: 41, owner: { kind: "ext", id: "ext:hum" } }]);
	});

	it("hu126_a_blank_title_makes_no_todo", async () => {
		const h = hum();

		await h.click({ title: "   " });
		await h.click({});
		await h.ask("@hum   ", null);

		expect(h.made).toEqual([]);
		expect(h.assigned).toEqual([]);
	});

	it("hu126_an_ask_naming_no_todo_makes_one", async () => {
		const h = hum();

		await h.ask("@hum Fix the login page", null);
		await h.ask("@hum what is the plan", "7");

		expect(h.made).toMatchObject([{ title: "Fix the login page" }]);
		expect(h.assigned).toHaveLength(1);
	});
});
