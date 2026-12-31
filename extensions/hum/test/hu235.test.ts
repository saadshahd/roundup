import { describe, expect, it } from "vitest";
import type { Element } from "../../../packages/contracts/generated/extension/Element";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { createPage, type PageHost } from "../src/setup-page.ts";
import { createTypes, type Store } from "../src/types.ts";
import type { Type } from "../src/type.ts";
import { made, run } from "./audit-history.ts";
import { change, findOut } from "./type-fixtures.ts";

const listPanel = (): Panel => ({ root: "root", elements: { root: { kind: "stack", children: [] } } });

const setup = async (over: Partial<PageHost> = {}, seeded: readonly Type[] = [change, findOut]) => {
	const kept = new Map<string, object>();
	const store: Store = { get: async ({ key }) => kept.get(key) ?? null, set: async ({ key, value }) => kept.set(key, value) && {} };
	const types = createTypes(store);
	const shown: Panel[] = [];

	for (const type of seeded) await types.save(type);

	const page = createPage({
		allowed: true,
		sorter: async () => undefined,
		read: async () => {
			throw new Error("not read");
		},
		keep: async () => undefined,
		kept: async () => undefined,
		save: async (type, examples) => void (await types.save(type, examples)),
		types: () => types.all(),
		offers: async () => [{ id: "claude", label: "Claude Code", models: [{ id: "opus", label: "Opus" }] }],
		inFlight: async () => ["Fix the login"],
		own: async () => [],
		undo: (name) => types.undo(name),
		hadTodo: async () => true,
		runsOn: async () => undefined,
		show: async (panel) => void shown.push(panel),
		...over,
	});

	const last = (): Panel => shown[shown.length - 1] ?? listPanel();
	const text = (): string => JSON.stringify(last());
	const click = async (action: string, args: { type?: string; value?: string; step?: string } = {}, inputs?: Record<string, string>) => (await page.click({ action, args, inputs }), await page.idle());

	await page.over(listPanel());
	await click("hum.types-of-work");

	return { page, click, text, last, types, shown };
};


const COLOURS = ["tone", "color", "colour", "fill", "background"];

const colourless = (element: Element | undefined): boolean => element !== undefined && COLOURS.every((key) => !(key in element));

describe("HU235", () => {
	it("hu235_an_open_step_draws_its_fields_as_plain_elements", async () => {
		const s = await setup();
		const { elements } = s.last();

		for (const id of ["checks-from", "checks-fails", "review-optional", "review-tick", "build-run", "build-prompt"]) {
			expect(elements[id], id).toBeDefined();
			expect(colourless(elements[id]), id).toBe(true);
		}

		expect(elements["build-run"]?.kind).toBe("select");
		expect(elements["build-prompt"]?.kind).toBe("text-area");
	});

	it("hu235_a_refused_save_draws_its_line_as_an_error_text", async () => {
		const s = await setup();

		await s.click("hum.move-down", { step: "review" });
		await s.click("hum.move-down", { step: "review" });
		await s.click("hum.save-type");

		const line = s.last().elements["review-fault"];

		expect(line).toEqual({ kind: "text", text: expect.stringContaining("Put Review before Merge"), error: true });
		expect(Object.keys(s.last().elements)).toContain("save-bar");
	});
});
