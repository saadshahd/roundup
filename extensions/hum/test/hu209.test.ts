import { describe, expect, it } from "vitest";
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

const labelsOf = (panel: Panel): string[] => Object.values(panel.elements).flatMap((one) => (one.kind === "button" ? [one.label] : []));

describe("hu209_the_editor_opens_from_types_of_work", () => {
	it("shows the types at the left and one type's steps at the right", async () => {
		const s = await setup();
		const split = s.last().elements.editor;

		expect(split?.kind).toBe("split");
		expect(labelsOf(s.last())).toEqual(expect.arrayContaining(["Change", "Find out", "Read this Project again", "Save"]));
		expect(s.text()).toContain("Review");
	});
});

describe("hu209_a_step_opens_with_its_fields", () => {
	it("gives each step but Ask move, Remove, its source, If it fails and Optional; the end step is fixed", async () => {
		const s = await setup();
		const ids = Object.keys(s.last().elements);

		expect(ids).toContain("checks-fails");
		expect(ids).toContain("checks-remove");
		expect(ids).not.toContain("ask-remove");
		expect(ids).not.toContain("merge-remove");
		expect(ids).not.toContain("merge-tick");
		expect(ids).not.toContain("build-tick");
		expect(ids).toContain("review-tick");
		expect(ids).toContain("issue-tick");
	});
});

describe("hu209_an_agent_step_shows_runs_on_and_prompt", () => {
	it("lists the engines and models offered and marks one that is gone", async () => {
		const s = await setup({}, [{ ...change, steps: change.steps.map((one) => (one.id === "build" ? { ...one, engine: "gone", model: "old" } : one)) }]);

		expect(s.text()).toContain("Claude Code");
		expect(s.text()).toContain("gone (not available)");
		expect(Object.keys(s.last().elements)).toContain("build-prompt");
		expect(Object.keys(s.last().elements)).not.toContain("review-prompt");
	});
});

describe("hu209_limits_show_and_do_not_change", () => {
	it("shows the limits as facts and no field changes them", async () => {
		const s = await setup();

		expect(s.last().elements["checks-limits"]?.kind).toBe("facts");
	});
});

describe("hu209_add_a_step_before_the_end", () => {
	it("puts a new step before Merge with Name and Who", async () => {
		const s = await setup();

		await s.click("hum.add-step", { value: "Agent" });

		const ids = Object.keys(s.last().elements);

		expect(ids).toContain("step-1-name");
		expect(ids).toContain("step-1-who");
		expect(s.text()).toContain("Not saved");
	});

	it("draws Add a step as a button in its own bar", async () => {
		const s = await setup();

		await s.click("hum.add-step", { value: "Agent" });

		expect(s.last().elements["add-step-bar"]).toMatchObject({ kind: "action-bar", children: ["add-step"] });
	});
});

describe("hu209_nothing_is_saved_while_editing", () => {
	it("keeps the stored type until Save", async () => {
		const s = await setup();

		await s.click("hum.add-step", { value: "You" });

		expect((await s.types.newest("Change"))?.version).toBe(1);
		expect((await s.types.newest("Change"))?.type.steps).toHaveLength(change.steps.length);
	});
});

describe("hu209_save_refuses_with_the_line_at_the_step", () => {
	it("refuses a step nothing reaches, no review before the merge and an unnamed step", async () => {
		const s = await setup();

		await s.click("hum.move-down", { step: "review" });
		await s.click("hum.move-down", { step: "review" });
		await s.click("hum.save-type");
		expect(s.text()).toContain("Put Review before Merge");
		expect(s.last().elements["review-fault"]).toMatchObject({ error: true });
		const path = s.last().elements["type-path"];
		const review = path?.kind === "path" ? path.steps.find((one) => one.id === "review") : undefined;

		expect(review?.mark).toBe("at-fault");
		expect(review?.open).toBeUndefined();

		await s.click("hum.discard");
		await s.click("hum.move-down", { step: "build" });
		await s.click("hum.save-type");
		expect(s.text()).not.toContain("fault\":{\"kind\":\"text\",\"text\":\"\"");

		await s.click("hum.discard");
		await s.click("hum.remove-step", { step: "review" });
		await s.click("hum.save-type");
		expect(s.text()).toContain("Put Review before Merge");

		await s.click("hum.discard");
		await s.click("hum.add-step", { value: "You" });
		await s.click("hum.save-type");
		expect(s.text()).toContain("Name the new step first.");
		expect((await s.types.newest("Change"))?.version).toBe(1);
	});

	it("refuses Review made optional and moving a step past the end", async () => {
		const s = await setup();

		await s.click("hum.edit", {}, { "review.tick": "true" });
		await s.click("hum.save-type");
		expect(s.text()).toContain("Review cannot be optional");

		await s.click("hum.discard");
		await s.click("hum.move-down", { step: "review" });
		await s.click("hum.move-down", { step: "review" });
		await s.click("hum.save-type");
		expect(s.text()).toMatch(/Nothing reaches|Put Review before Merge/);
	});
});

describe("hu209_discard_and_undo", () => {
	it("adds a step, changes Review's model, saves, names the Todos in flight and undoes", async () => {
		const s = await setup();

		await s.click("hum.add-step", { value: "Agent" });
		await s.click("hum.edit", {}, { "review.run": "claude|opus", "step-1.name": "Lint", "step-1.prompt": "Run the linter" });
		await s.click("hum.save-type");

		const saved = await s.types.newest("Change");

		expect(saved?.version).toBe(2);
		expect(saved?.type.steps.find((one) => one.id === "review")).toMatchObject({ engine: "claude", model: "opus", edited: true });
		expect(saved?.type.steps.map((one) => one.name)).toContain("Lint");
		expect(s.text()).not.toContain("New Todos take what you save.");
		expect(s.text()).toContain("Saved for new Todos.");
		expect(s.text()).toContain("Fix the login");

		await s.click("hum.undo-save");
		expect((await s.types.newest("Change"))?.type.steps.map((one) => one.name)).not.toContain("Lint");

		await s.click("hum.add-step", { value: "You" });
		await s.click("hum.discard");
		expect(s.text()).not.toContain("Not saved");
	});

	it("marks the first edit of a step used through same as this type's own", async () => {
		const shared = { ...change, name: "Copy", steps: change.steps.map((one) => (one.id === "build" ? { ...one, same: { type: "Change", step: "build" } } : one)) };
		const s = await setup({}, [change, shared]);

		await s.click("hum.pick-type", { type: "Copy" });
		expect(s.text()).toContain("Same step as in Change");

		await s.click("hum.edit", {}, { "build.prompt": "Do it differently" });
		await s.click("hum.save-type");

		const copy = (await s.types.newest("Copy"))?.type.steps.find((one) => one.id === "build");

		expect(copy?.same).toBeUndefined();
		expect(copy?.prompt).toBe("Do it differently");
	});
});

describe("hu209_an_unsaved_edit_survives_a_redraw_not_a_restart", () => {
	it("keeps the draft on redraw and looking elsewhere, and drops it in a new page", async () => {
		const s = await setup();

		await s.click("hum.add-step", { value: "You" });
		await s.page.draw();
		await s.click("hum.close");
		await s.click("hum.types-of-work");
		expect(s.text()).toContain("Not saved");

		const again = await setup();

		expect(again.text()).not.toContain("Not saved");
	});
});

describe("hu209_read_again_then_stop_keeps_the_types", () => {
	it("returns to the editor on Stop with the types kept", async () => {
		let release: () => void = () => undefined;
		const s = await setup({ read: (watch) => new Promise((_, reject) => void (release = () => reject(new Error(String(watch.halted()))))) });

		await s.page.click({ action: "hum.read-again", args: {} });
		await new Promise((done) => setTimeout(done, 5));
		expect(s.text()).toContain("Reading how you work");

		await s.page.click({ action: "hum.stop-read", args: {} });
		release();
		await s.page.idle();
		expect(labelsOf(s.last())).toContain("Change");
		expect((await s.types.all()).map((type) => type.name)).toEqual(["Change", "Find out"]);
	});
});

describe("hu209_accepting_again_keeps_edited_steps", () => {
	it("does not overwrite a type whose step the user edited", async () => {
		const edited = { ...change, steps: change.steps.map((one) => (one.id === "build" ? { ...one, prompt: "Mine", edited: true as const } : one)) };
		const s = await setup({}, [edited]);
		const audit = await run(made([{ n: 60, kind: "change" }, { n: 25, kind: "draft" }, { n: 15, kind: "find" }]));
		const again = await setup({ read: async () => audit, types: async () => [edited] }, [edited]);

		await again.click("hum.read-again");
		await again.click("hum.accept");
		expect((await again.types.newest("Change"))?.version).toBe(1);
		expect(s.text()).toContain("Change");
	});
});

describe("hu209_an_own_kind_is_listed_read_only", () => {
	it("says where a Project's own kind lives", async () => {
		const s = await setup({ own: async () => ["mine"] });

		expect(s.text()).toContain("This type is in .hum/kinds/mine.json. Edit it there.");
	});
});

describe("hu209_a_name_or_rule_only_edit_turns_save_on", () => {
	it("sends Name and Rule with hum.edit, and Save stores the text", async () => {
		const s = await setup();

		await s.click("hum.add-step", { value: "You" });
		await s.click("hum.save-type", {}, { "step-1.name": "Tidy" });

		const named = Object.values(s.last().elements).find((one) => one.kind === "input" && one.label === "Name");

		expect(named).toMatchObject({ action: { name: "hum.edit" } });
		expect((await s.types.newest("Change"))?.version).toBe(2);

		await s.click("hum.edit", {}, { "step-1.name": "Sweep" });

		const save = Object.values(s.last().elements).find((one) => one.kind === "button" && one.label === "Save");

		expect(save).toMatchObject({ off: false });
		await s.click("hum.save-type");
		expect((await s.types.newest("Change"))?.type.steps.map((one) => one.name)).toContain("Sweep");
	});

	it("keeps Save off with nothing changed", async () => {
		const s = await setup();
		const save = Object.values(s.last().elements).find((one) => one.kind === "button" && one.label === "Save");

		expect(save).toMatchObject({ off: true });
	});
});

describe("hu209_the_editor_looks_as_drawn", () => {
	const el = (s: Awaited<ReturnType<typeof setup>>, id: string) => s.last().elements[id];

	it("hu209_heading_rows_and_save_bar", async () => {
		const s = await setup();

		expect(el(s, "editor-head")).toMatchObject({ kind: "heading", text: "Hum runs 2 types of work here" });
		expect(el(s, "pick-Change")).toMatchObject({ row: { note: "Done when: its PR is reviewed and merged", selected: true } });
		expect(el(s, "pick-Find out")).toMatchObject({ row: { selected: false } });
		expect(el(s, "type-done")).toMatchObject({ text: "Done when: its PR is reviewed and merged" });
		expect(el(s, "save")).toMatchObject({ off: true });
		expect(el(s, "discard")).toBeUndefined();
		expect(el(s, "after")).toMatchObject({ text: "New Todos take what you save. Todos in flight keep the flow they started with." });

		await s.click("hum.edit", {}, { "build.prompt": "Do it differently" });

		expect(el(s, "pick-Change")).toMatchObject({ row: { side: "Not saved" } });
		expect(el(s, "save")).toMatchObject({ off: false });
		expect(el(s, "discard")).toMatchObject({ label: "Discard" });
	});

	it("hu209_after_a_save_undo_sits_beside_save_and_flight_is_named", async () => {
		const s = await setup();

		await s.click("hum.edit", {}, { "build.prompt": "Do it differently" });
		await s.click("hum.save-type");

		expect(el(s, "save-bar")).toMatchObject({ children: expect.arrayContaining(["save", "undo"]) });
		expect(el(s, "flying")).toMatchObject({ text: "Saved for new Todos. In flight, still on the flow they started with: Fix the login" });
	});

	it("hu209_steps_one_add_button_who_segments_and_one_runs_on", async () => {
		const s = await setup();

		await s.click("hum.add-step");

		const buttons = Object.values(s.last().elements).filter((one) => one.kind === "button" && one.label.startsWith("Add"));

		expect(buttons).toHaveLength(1);
		expect(el(s, "step-1-who")).toMatchObject({ kind: "segments", value: "step-1-who-Agent" });
		expect(el(s, "step-1-fails")).toMatchObject({ value: "you" });
		expect(el(s, "build-run")).toMatchObject({ kind: "select", label: "Runs on" });
		expect(el(s, "build-model")).toBeUndefined();
		expect(el(s, "build-bar")).toMatchObject({ kind: "action-bar", default: "", children: ["build-up", "build-down", "build-remove"] });

		await s.click("hum.set-who", { step: "step-1", value: "You" });

		expect(el(s, "step-1-who")).toMatchObject({ value: "step-1-who-You" });
		expect(el(s, "step-1-run")).toBeUndefined();

		const path = el(s, "type-path");
		const added = path?.kind === "path" ? path.steps.find((one) => one.id === "step-1") : undefined;

		expect(added).toMatchObject({ mark: "added", at: { kind: "you" } });
	});

	it("hu209_a_closed_step_shows_its_run_skip_and_failure", async () => {
		const s = await setup();
		const path = el(s, "type-path");
		const build = path?.kind === "path" ? path.steps.find((one) => one.id === "build") : undefined;

		expect(path).toMatchObject({ joined: true });
		expect(build?.note).toContain("If it fails:");
		expect(build?.at).toMatchObject({ kind: "label", text: "Agent" });
	});
});
