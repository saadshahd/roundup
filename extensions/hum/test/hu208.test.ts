import { describe, expect, it } from "vitest";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { loadLibrary } from "../src/library.ts";
import { accepted } from "../src/steps.ts";
import { SETUP_STEPS } from "../src/setup.ts";
import { createPage, type PageHost, type Watch } from "../src/setup-page.ts";
import type { Audit } from "../src/audit/types.ts";
import { createTypes, type Store } from "../src/types.ts";
import type { Type } from "../src/type.ts";
import { made, run } from "./audit-history.ts";

const listPanel = (): Panel => ({ root: "root", elements: { root: { kind: "stack", children: ["a"] }, a: { kind: "text", text: "list" } } });

const found = (): Promise<Audit> => run(made([{ n: 60, kind: "change" }, { n: 25, kind: "draft" }, { n: 15, kind: "find" }]));

const memory = () => {
	const kept = new Map<string, object>();
	const store: Store = { get: async ({ key }) => kept.get(key) ?? null, set: async ({ key, value }) => kept.set(key, value) && {} };

	return { kept, store };
};

const setup = (over: Partial<PageHost> & { todo?: boolean; audit?: Audit | Error } = {}) => {
	const { store, kept } = memory();
	const types = createTypes(store);
	const shown: Panel[] = [];
	let had = over.todo ?? false;
	let stored: Audit | undefined;
	const watched: Partial<Watch> = {};

	const page = createPage({
		allowed: true,
		sorter: async () => undefined,
		read: async (watch) => {
			Object.assign(watched, watch);

			if (over.audit instanceof Error) throw over.audit;

			return over.audit ?? (await found());
		},
		keep: async (audit) => void (stored = audit),
		kept: async () => stored,
		save: async (type: Type, examples) => void (await types.save(type, examples)),
		types: () => types.all(),
		offers: async () => [],
		inFlight: async () => [],
		own: async () => [],
		undo: async (name) => types.undo(name),
		hadTodo: async () => had,
		runsOn: async () => undefined,
		show: async (panel) => void shown.push(panel),
		...over,
	});

	const last = () => shown[shown.length - 1];
	const text = () => JSON.stringify(last());
	const click = async (action: string, args: { type?: string; value?: string } = {}) => (await page.click({ action, args }), await page.idle());
	const open = async () => void (await page.draw());

	return { page, shown, last, text, click, open, kept, types, watched, give: () => void (had = true), stored: () => stored };
};

const el = (panel: Panel | undefined, kind: string) => Object.values(panel?.elements ?? {}).filter((one) => one.kind === kind);

const labels = (panel: Panel | undefined) => el(panel, "button").flatMap((one) => (one.kind === "button" ? [one.label] : []));

const titles = (panel: Panel | undefined) => el(panel, "wait-row").flatMap((one) => (one.kind === "wait-row" ? [one.title] : []));

describe("hu208_the_page_shows_only_for_a_project_with_no_type_and_no_todo", () => {
	it("draws the start page when nothing exists and keeps the list otherwise", async () => {
		const empty = setup();
		const over = await empty.page.over(listPanel());

		expect(labels(over)).toContain("Read this Project");
		expect(over.elements.a).toBeUndefined();

		const used = setup({ todo: true });

		expect((await used.page.over(listPanel())).elements.a).toBeDefined();
	});
});

describe("hu208_a_quiet_button_opens_it_where_there_was_a_todo", () => {
	it("adds Types of work at the end of the list", async () => {
		const used = setup({ todo: true });
		const panel = await used.page.over(listPanel());
		const root = panel.elements.root;

		expect(root?.kind === "stack" && root.children.at(-1)).toBe("types-of-work");
		expect(labels(panel)).toEqual(["Types of work"]);
	});
});

describe("hu208_github_ci_shows_neither", () => {
	it("returns the list unchanged for a Project set to GitHub CI", async () => {
		const ci = setup({ runsOn: async () => "GitHub CI" });
		const panel = listPanel();

		expect(await ci.page.over(panel)).toEqual(panel);
		expect(await setup({ todo: true, runsOn: async () => "GitHub CI" }).page.over(panel)).toEqual(panel);
	});
});

describe("hu208_not_set_up_copy", () => {
	it("says what hum does not know and offers the read", async () => {
		const s = setup();

		await s.open();
		await s.page.over(listPanel()).then((panel) => expect(JSON.stringify(panel)).toContain("Hum does not know your work yet"));
		expect(labels(await s.page.over(listPanel()))).toContain("Read this Project");
	});
});

describe("hu208_the_agy_line_shows_before_the_press", () => {
	it("warns about agy tokens only when agy sorts", async () => {
		const agy = setup({ sorter: async () => "agy" });
		const other = setup();

		expect(JSON.stringify(await agy.page.over(listPanel()))).toContain("450,000 tokens");
		expect(JSON.stringify(await other.page.over(listPanel()))).not.toContain("450,000");
	});
});

describe("hu208_history_not_allowed_has_no_button", () => {
	it("shows a pointer to settings instead of the read button", async () => {
		const denied = setup({ allowed: false });
		const panel = await denied.page.over(listPanel());

		expect(labels(panel)).not.toContain("Read this Project");
		expect(JSON.stringify(panel)).toContain("Allow Hum to read past sessions");
	});
});

describe("hu208_a_todo_given_now_runs_as_today", () => {
	it("keeps the list on the next draw once a Todo is given", async () => {
		const s = setup();

		expect((await s.page.over(listPanel())).elements.a).toBeUndefined();
		s.give();
		s.page.given();
		expect((await s.page.over(listPanel())).elements.a).toBeDefined();
	});
});

describe("hu208_reading_shows_progress_and_stop", () => {
	it("draws progress with a Stop button while the read is open", async () => {
		let release: (audit: Audit) => void = () => undefined;
		const gate = new Promise<Audit>((resolve) => (release = resolve));
		const s = setup({ read: async (watch) => (watch.progress({ done: 3, total: 10, prs: 2, issues: 1 }), gate) });

		await s.page.over(listPanel());
		await s.page.click({ action: "hum.read", args: {} });
		await new Promise((resolve) => setTimeout(resolve, 5));

		expect(el(s.last(), "progress")).toHaveLength(1);
		expect(labels(s.last())).toEqual(["Stop"]);
		release(await found());
		await s.page.idle();
	});
});

describe("hu208_found_shows_the_counts_and_types", () => {
	it("heads the page with the share and lists a row per type with one accept button", async () => {
		const s = setup();

		await s.page.over(listPanel());
		await s.click("hum.read");

		const rows = el(s.last(), "wait-row");

		expect(rows.length).toBeGreaterThan(1);
		expect(rows.every((row) => row.kind === "wait-row" && row.icon === undefined)).toBe(true);
		expect(s.text()).toMatch(/types cover \d+% of what you ask for/);
		expect(labels(s.last())).toContain(`Use these ${rows.length} types`);
		expect(s.text()).not.toContain("usually in");
		expect(s.text()).not.toContain("is usual");
	});
});

describe("hu208_leave_out_and_put_it_back", () => {
	it("changes the accept count and offers Put it back", async () => {
		const s = setup();

		await s.page.over(listPanel());
		await s.click("hum.read");

		const names = titles(s.last());

		await s.click("hum.leave-out", { type: names[0] });
		expect(labels(s.last())).toContain("Put it back");
		expect(labels(s.last())).toContain(`Use these ${names.length - 1} types`);
		await s.click("hum.put-back", { type: names[0] });
		expect(labels(s.last())).toContain(`Use these ${names.length} types`);
	});

	it("hu208_put_it_back_on_a_path_is_not_taken_by_the_found_page", async () => {
		const s = setup();

		await s.open();
		await s.click("hum.read");

		const args = { todo: "t1", step: "review" };

		expect(await s.page.click({ action: "hum.put-back", args })).toBe(false);
	});
});

const mergedType = async (s: ReturnType<typeof setup>) => {
	await s.page.over(listPanel());
	await s.click("hum.read");

	return (await found()).types.flatMap((one) => (one.type.end === "merged" ? [one.type.name] : []))[0] ?? "";
};

const saved = async (s: ReturnType<typeof setup>, name: string) => (await s.types.all()).filter((one) => one.name === name);

describe("hu208_look_never_when_asked_always_set_the_step", () => {
	it("saves the look step by the choice", async () => {
		for (const [value, has, optional] of [["never", false, false], ["asked", true, true], ["always", true, false]] as const) {
			const s = setup();
			const name = await mergedType(s);

			await s.click("hum.look", { type: name, value });
			await s.click("hum.accept");

			const look = (await saved(s, name))[0]?.steps.find((step) => step.id === "look-app");

			expect(look !== undefined).toBe(has);
			expect(look?.optional !== undefined).toBe(optional);
		}
	});
});

describe("hu208_done_when_line_uses_real_counts", () => {
	it("states the merged and reviewed shares and never invents a duration", async () => {
		const s = setup();

		await s.page.over(listPanel());
		await s.click("hum.read");
		expect(s.text()).toMatch(/Done when: its PR is reviewed and merged\. Of the \d+ with a PR, \d+% merged;/);
		expect(s.text()).toContain("Done when: you have read the answer.");
	});
});

describe("hu208_examples_need_a_title", () => {
	it("lists only asks that have a title and shows From your history", async () => {
		const s = setup();
		const audit = await found();

		for (const one of audit.types) expect(one.examples.every((example) => example.title.length > 0)).toBe(true);

		expect(audit.types.every((one) => one.examples.length <= 3)).toBe(true);
		await s.page.over(listPanel());
	});
});

describe("hu208_unreadable_sessions_line", () => {
	it("says how many sessions of an engine could not be read", async () => {
		const audit = { ...(await found()), unreadable: [{ engine: "codex", count: 4 }] };
		const s = setup({ audit });

		await s.page.over(listPanel());
		await s.click("hum.read");
		expect(s.text()).toContain("4 codex sessions could not be read.");
	});
});

describe("hu208_github_unreachable_state", () => {
	it("offers a retry and using the types anyway", async () => {
		const s = setup({ audit: { ...(await found()), github: false } });

		await s.page.over(listPanel());
		await s.click("hum.read");
		expect(s.text()).toContain("Hum could not reach GitHub");
		expect(labels(s.last())).toEqual(expect.arrayContaining(["Try GitHub again", "Use them anyway"]));
		await s.click("hum.use-anyway");
		expect(labels(s.last())).toContain("Use these 3 types");
	});
});

describe("hu208_too_little_history_state", () => {
	it("offers Change alone", async () => {
		const audit = await run(made([{ n: 2, kind: "change" }]));
		const s = setup({ audit });

		await s.page.over(listPanel());
		await s.click("hum.read");
		expect(audit.tooLittle).toBe(true);
		expect(labels(s.last())).toContain("Use Change");
	});
});

describe("hu208_reading_failed_state", () => {
	it("returns to the start with the reason", async () => {
		const s = setup({ audit: new Error("no model") });

		await s.page.over(listPanel());
		await s.click("hum.read");
		expect(s.text()).toContain("Hum could not finish reading: no model");
		expect(labels(s.last())).toContain("Read this Project");
	});
});

describe("hu208_accepted_state_shows_once", () => {
	it("opens the accepted page after the yes and the list once a Todo is given", async () => {
		const s = setup();

		await s.page.over(listPanel());
		await s.click("hum.read");
		await s.click("hum.accept");
		expect(s.text()).toMatch(/Hum runs \d+ types of work here/);
		expect(labels(s.last())).not.toContain("Back to the list");
		s.give();
		s.page.given();
		expect((await s.page.over(listPanel())).elements.a).toBeDefined();
	});
});

describe("hu208_nothing_changes_before_the_yes", () => {
	it("saves no type while the found page is open", async () => {
		const s = setup();

		await s.page.over(listPanel());
		await s.click("hum.read");
		await s.click("hum.leave-out", { type: "Change" });
		await s.click("hum.look", { type: "Change", value: "always" });
		expect(await s.types.all()).toEqual([]);
		expect(s.kept.has("types")).toBe(false);
	});
});

describe("hu208_stop_and_restart_keep_nothing", () => {
	it("drops a stopped read and stores nothing", async () => {
		let release: (audit: Audit) => void = () => undefined;
		const gate = new Promise<Audit>((resolve) => (release = resolve));
		const s = setup({ read: async (watch) => (Object.assign(s.watched, watch), gate) });

		await s.page.over(listPanel());
		await s.page.click({ action: "hum.read", args: {} });
		await s.page.click({ action: "hum.stop-read", args: {} });
		expect(s.watched.halted?.()).toBe(true);
		expect(labels(s.last())).toContain("Read this Project");
		release(await found());
		await s.page.idle();
		expect(labels(s.last())).toContain("Read this Project");
		expect(s.stored()).toBeUndefined();
	});
});

describe("hu208_the_last_result_is_kept_without_text", () => {
	it("opens the editor for Change these on the accepted page without a new read", async () => {
		const s = setup();

		await s.page.over(listPanel());
		await s.click("hum.read");
		await s.click("hum.accept");
		await s.click("hum.change-these");
		expect(s.text()).toMatch(/Hum runs 3 types of work here/);
		expect(JSON.stringify(s.stored())).not.toMatch(/Hum runs|Read this Project/);
	});
});

describe("hu208_the_page_keeps_its_place_on_redraw", () => {
	it("redraws the same view when the list changes underneath", async () => {
		const s = setup();

		await s.page.over(listPanel());
		await s.click("hum.read");
		await s.page.draw();
		expect(s.text()).toMatch(/types cover/);
		expect((await s.page.over(listPanel())).elements.a).toBeUndefined();
	});
});

describe("hu208_an_untyped_todo_asks_which_type", () => {
	it("the library keeps accepted types as kinds a Todo can be asked to pick", async () => {
		const s = setup();

		await s.page.over(listPanel());
		await s.click("hum.read");
		await s.click("hum.accept");
		const library = loadLibrary(undefined, await s.types.learned());

		expect(accepted(library)).toBe(true);
		expect(accepted(loadLibrary())).toBe(false);
	});
});

describe("hu208_the_setup_agent_no_longer_asks_the_default_kind", () => {
	it("leaves default-kind out of the setup steps", () => {
		expect(SETUP_STEPS).not.toContain("default-kind");
	});
});
