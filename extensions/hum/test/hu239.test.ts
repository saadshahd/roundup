import { describe, expect, it } from "vitest";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { createPage, type PageHost } from "../src/setup-page.ts";
import { createTypes, type Store } from "../src/types.ts";
import type { Type } from "../src/type.ts";
import { change, findOut } from "./type-fixtures.ts";

const listPanel = (): Panel => ({ root: "root", elements: { root: { kind: "stack", children: [] } } });

const open = async (seeded: readonly Type[] = [change, findOut], over: Partial<PageHost> = {}) => {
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
		inFlight: async () => [],
		own: async () => [],
		undo: (name) => types.undo(name),
		hadTodo: async () => true,
		runsOn: async () => undefined,
		show: async (panel) => void shown.push(panel),
		...over,
	});

	await page.over(listPanel());
	await page.click({ action: "hum.types-of-work", args: {} });
	await page.idle();

	return { panel: (): Panel => shown[shown.length - 1] ?? listPanel(),
		text: (): string => JSON.stringify(shown[shown.length - 1]), page, shown };
};

describe("HU239", () => {
	it("hu239_the_fails_line_names_the_step_and_the_fixes", async () => {
		const t = await open();

		expect(t.text()).toContain("If it fails: back to Build and open a PR, after 3 fixes to you");
		expect(t.text()).toContain('"label":"Back to Build and open a PR, after 3 fixes to you"');
		expect(t.text()).not.toContain('"label":"Back to Build and open a PR"');
	});

	it("hu239_the_merge_step_names_hum", async () => {
		const t = await open();

		const path = Object.values(t.panel().elements).find((one) => one.kind === "path");
		const merge = path?.kind === "path" ? path.steps.find((step) => step.id === "merge") : undefined;

		expect(merge?.at).toEqual({ kind: "label", text: "Hum" });
	});

	it("hu239_done_when_reads_as_drawn_in_the_list_and_the_heading", async () => {
		const t = await open();

		expect(t.text()).toContain("Done when: its PR is reviewed and merged");
		expect(t.text()).not.toMatch(/Done when: [^"]*\./);
	});
});
