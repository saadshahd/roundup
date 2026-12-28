import { describe, expect, it, vi } from "vitest";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import type { HistoryAsk } from "../../../packages/contracts/generated/history/HistoryAsk";
import type { HistoryMark } from "../../../packages/contracts/generated/history/HistoryMark";
import type { Github, Pr } from "../src/audit/types.ts";
import { createLearn, type Ended, type Looked } from "../src/learn.ts";
import { createPage } from "../src/setup-page.ts";
import { createTypes, type Store } from "../src/types.ts";
import type { Type } from "../src/type.ts";
import { change, draftFirst } from "./type-fixtures.ts";

const HOUR = 3_600_000;

const mark = (kind: HistoryMark["kind"], at: number, number?: number): HistoryMark => (number === undefined ? { kind, at } : { kind, at, number });

const pr = (number: number, createdAt: number, mergedAt: number): Pr => ({ number, createdAt, mergedAt, approved: true, sentBack: 0, folders: ["extensions"], title: undefined });

const askOf = (todo: number, marks: HistoryMark[], extra: Partial<HistoryAsk> = {}): HistoryAsk => ({ id: `a${todo}`, engine: "claude", start: 0, end: HOUR, title: `Todo ${todo}`, from: "", marks, ...extra });

const lookedAt = (todo: number): HistoryAsk => askOf(todo, [mark("draft", 10), mark("issue", 20, 1000 + todo), mark("reply", 2500)]);

const githubOf = (todo: number): Github => ({ prs: new Map([[2000 + todo, pr(2000 + todo, 2000, 3000)]]), issues: new Map([[1000 + todo, [2000 + todo]]]) });

const runOf = (over: Ended = {}): Ended => ({ version: 1, since: 0, ...over });

class Calls {
	readonly marks: number[] = [];
	readonly github: { prs: readonly number[]; issues: readonly number[] }[] = [];
	readonly outside: (number | undefined)[] = [];
}

const world = async (seeded: readonly Type[] = [draftFirst], over: { marks?: (todo: number) => HistoryAsk | undefined; outside?: HistoryAsk[]; tooLittle?: boolean; github?: () => Promise<Github> } = {}) => {
	const kept = new Map<string, object>();
	const store: Store = { get: async ({ key }) => kept.get(key) ?? null, set: async ({ key, value }) => kept.set(key, value) && {} };
	const types = createTypes(store);
	let looked: Looked | undefined;
	let clock = Date.UTC(2026, 11, 28, 12);
	const calls = new Calls();

	for (const type of seeded) await types.save(type);

	const host = {
		load: async () => looked ?? { cases: {}, out: {}, ended: 0 },
		save: async (state: Looked) => void (looked = structuredClone(state)),
		types: async () => Promise.all((await types.all()).map(async (type) => ({ type, version: (await types.newest(type.name))?.version ?? 0 }))),
		marks: async (todo: number) => (calls.marks.push(todo), (over.marks ?? lookedAt)(todo)),
		outside: async (since: number | undefined) => (calls.outside.push(since), over.outside ?? []),
		github: async (prs: readonly number[], issues: readonly number[]) => (calls.github.push({ prs, issues }), over.github === undefined ? githubOf(prs[0] === undefined ? (issues[0] ?? 0) - 1000 : prs[0] - 2000) : over.github()),
		add: (type: Type) => types.save(type).then(() => undefined),
		undo: (name: string) => types.undo(name),
		inFlight: async () => ["#7"],
		tooLittle: async () => over.tooLittle ?? false,
		now: () => clock,
	};

	const learn = createLearn(host);
	const version = async (name: string): Promise<number> => (await types.newest(name))?.version ?? 0;

	return { learn, types, calls, version, restart: () => createLearn(host), tick: (ms: number) => void (clock += ms), looked: () => looked };
};

const end = async (w: Awaited<ReturnType<typeof world>>, todo: number, name = "Draft first", run: Ended = {}) => w.learn.ended(todo, runOf({ version: await w.version(name), ...run }), name, `Todo ${todo}`);

const endMany = async (w: Awaited<ReturnType<typeof world>>, count: number, name = "Draft first") => {
	for (let todo = 1; todo <= count; todo++) await end(w, todo, name);
};

const listPanel = (): Panel => ({ root: "root", elements: { root: { kind: "stack", children: [] } } });

const page = async (w: Awaited<ReturnType<typeof world>>) => {
	const shown: Panel[] = [];

	const ui = createPage({
		allowed: true,
		sorter: async () => undefined,
		read: async () => {
			throw new Error("not read");
		},
		keep: async () => undefined,
		kept: async () => undefined,
		save: async (type) => void (await w.types.save(type)),
		types: () => w.types.all(),
		offers: async () => [],
		inFlight: async () => ["#7"],
		own: async () => [],
		undo: (name) => w.types.undo(name),
		hadTodo: async () => true,
		runsOn: async () => undefined,
		show: async (panel) => void shown.push(panel),
		learn: w.learn,
	});

	const last = (): Panel => shown[shown.length - 1] ?? listPanel();
	const labels = (): string[] => Object.values(last().elements).flatMap((one) => (one.kind === "button" ? [one.label] : []));
	const click = async (action: string) => (await ui.click({ action, args: {} }), await ui.idle());

	await ui.over(listPanel());

	return { ui, last, labels, click, text: (): string => JSON.stringify(last()), over: () => ui.over(listPanel()) };
};

describe("hu213_the_marks_are_read_once_at_the_end", () => {
	it("reads that Todo's marks once and GitHub once, counting under the type it ended on", async () => {
		const w = await world();

		await end(w, 1);

		expect(w.calls.marks).toEqual([1]);
		expect(w.calls.github).toHaveLength(1);
		expect(w.looked()?.cases["Draft first"]?.map((one) => one.key)).toEqual(["1"]);
		expect(w.looked()?.cases["Draft first"]?.[0]?.extra.map((one) => one.id)).toContain("look-app");
	});

	it("leaves a Todo out of the count when a read fails, and does not try again", async () => {
		const w = await world([draftFirst], { github: async () => Promise.reject(new Error("offline")) });

		await end(w, 1);
		w.tick(HOUR);

		expect(w.looked()).toBeUndefined();
		expect(w.calls.github).toHaveLength(1);
	});
});

describe("hu213_the_run_adds_its_own_marks", () => {
	it("adds the PR hum opened and the answer given while it was open", async () => {
		const w = await world([draftFirst], { marks: (todo) => askOf(todo, [mark("draft", 10)]) });

		await end(w, 3, "Draft first", { pr: { number: 2003 }, replies: [2500] });

		expect(w.calls.github[0]?.prs).toEqual([2003]);
		expect(w.looked()?.cases["Draft first"]?.[0]?.extra.map((one) => one.id)).toContain("look-app");
	});
});

describe("hu213_no_timer_no_model", () => {
	it("reads nothing while hum is left alone", async () => {
		vi.useFakeTimers();

		const w = await world();

		await vi.advanceTimersByTimeAsync(24 * HOUR);
		await w.learn.proposal();
		vi.useRealTimers();

		expect(w.calls).toEqual({ marks: [], github: [], outside: [] });
	});
});

describe("hu213_a_skip_or_a_change_proposes_nothing", () => {
	it("reads nothing for a Todo with a skipped step or on an older version of the type", async () => {
		const w = await world();

		for (let todo = 1; todo <= 6; todo++) await end(w, todo, "Draft first", todo % 2 === 0 ? { skips: { review: { by: "you", why: "no" } } } : { version: 99 });

		expect(w.calls.marks).toEqual([]);
		expect(await w.learn.proposal()).toBeUndefined();
	});
});

describe("hu213_a_proposal_needs_more_than_half_and_5", () => {
	it("proposes at 5 of 5, not at 4 of 4, and not at exactly half", async () => {
		const four = await world();

		await endMany(four, 4);
		expect(await four.learn.proposal()).toBeUndefined();
		await end(four, 5);
		expect((await four.learn.proposal())?.step.id).toBe("look-app");

		const half = await world([draftFirst], { marks: (todo) => (todo % 2 === 0 ? lookedAt(todo) : askOf(todo, [mark("draft", 10), mark("issue", 20, 1000 + todo)])) });

		await endMany(half, 6);
		expect(await half.learn.proposal()).toBeUndefined();
		await end(half, 8);
		expect((await half.learn.proposal())?.count).toBe(4);
	});
});

describe("hu213_the_proposal_page", () => {
	it("opens from a line at the end of the list with the counts, the cases in a fold, those in flight and the path", async () => {
		const w = await world();

		await endMany(w, 5);

		const p = await page(w);
		const list = await p.over();

		expect(JSON.stringify(list)).toContain("Add a step to Draft first?");

		await p.click("hum.open-proposal");

		expect(p.text()).toContain("The 5 cases");
		expect(p.text()).toContain("5 of 5 Draft first Todos");
		expect(p.text()).toContain("#7");
		expect(Object.values(p.last().elements).some((one) => one.kind === "path" && one.steps.some((s) => s.mark === "added" && s.name === "Look at it in the App"))).toBe(true);
	});
});

describe("hu213_one_at_a_time_most_cases_first", () => {
	it("proposes the type with the most cases first", async () => {
		const w = await world([draftFirst, change], { marks: (todo) => (todo > 100 ? askOf(todo, [mark("issue", 20, 1000 + todo), mark("reply", 2500)]) : lookedAt(todo)) });

		await endMany(w, 5);

		for (let todo = 101; todo <= 107; todo++) await end(w, todo, "Change");

		expect((await w.learn.proposal())?.type).toBe("Change");
	});
});

describe("hu213_add_and_leave_out_have_undo", () => {
	it("Add the step saves a new version with Undo; Leave it out is kept across a restart and Look again", async () => {
		const w = await world();

		await endMany(w, 5);

		const p = await page(w);

		await p.over();
		await p.click("hum.open-proposal");
		await p.click("hum.add-proposal");

		expect(p.text()).toContain("Draft first now has the step");
		expect(p.text()).toContain("New Todos take it from today.");
		expect((await w.types.newest("Draft first"))?.type.steps.map((s) => s.id)).toContain("look-app");
		expect((await w.types.newest("Draft first"))?.type.steps.map((s) => s.id).slice(-2)).toEqual(["look-app", "merge"]);

		await p.click("hum.undo-proposal");

		expect((await w.types.newest("Draft first"))?.type.steps.map((s) => s.id)).not.toContain("look-app");

		await p.click("hum.leave-proposal");

		expect(p.text()).toContain("Draft first stays as it was");
		expect(p.text()).toContain("Hum will not propose this step again.");
		expect(await w.restart().proposal()).toBeUndefined();

		await w.learn.again();
		expect(await w.restart().proposal()).toBeUndefined();

		await p.click("hum.undo-proposal");
		expect((await w.learn.proposal())?.step.id).toBe("look-app");
	});
});

describe("hu213_nothing_changes_before_the_yes", () => {
	it("opening the page saves no version", async () => {
		const w = await world();

		await endMany(w, 5);

		const before = await w.version("Draft first");
		const p = await page(w);

		await p.over();
		await p.click("hum.open-proposal");

		expect(await w.version("Draft first")).toBe(before);
	});
});

describe("hu213_your_types_still_fit_after_20", () => {
	it("says so in the editor above Read this Project again, with the day", async () => {
		const w = await world([draftFirst], { marks: (todo) => askOf(todo, [mark("draft", 10), mark("issue", 20, 1000 + todo)]) });

		await endMany(w, 19);
		expect(await w.learn.line()).toBeUndefined();
		await end(w, 20);

		const p = await page(w);

		await p.over();
		await p.click("hum.types-of-work");

		expect(p.text()).toContain("Your types still fit");
		expect(p.text()).toContain("Looked December 28");

		const ids = Object.keys(p.last().elements);

		expect(ids.indexOf("fit")).toBeLessThan(ids.indexOf("again"));
	});
});

describe("hu213_look_again_uses_code_alone", () => {
	it("reads asks made outside hum since the last read, leaving out those it cannot place", async () => {
		const outside = [
			...[1, 2, 3, 4, 5].map((n) => askOf(100 + n, [mark("draft", 10), mark("issue", 20, 1000 + n), mark("reply", 2500)], { id: `o${n}` })),
			askOf(1, [mark("draft", 10)], { id: "hum", todo: { id: 9, done: true } }),
			askOf(2, [], { id: "none" }),
		];

		const w = await world([draftFirst], { outside, github: async () => githubOf(1) });

		await w.learn.stamp();
		await w.learn.again();

		expect(w.calls.outside).toEqual([expect.any(Number)]);
		expect(w.looked()?.cases["Draft first"]?.map((one) => one.key)).toEqual(["o1", "o2", "o3", "o4", "o5"]);
		expect(w.calls.marks).toEqual([]);
	});
});

describe("hu213_too_little_history_line", () => {
	it("says Hum has enough to look again and opens the read", async () => {
		const w = await world([draftFirst], { tooLittle: true, marks: (todo) => askOf(todo, [mark("draft", 10), mark("issue", 20, 1000 + todo)]) });

		await endMany(w, 20);

		expect(await w.learn.line()).toEqual({ text: "Hum has enough to look again", open: true });
	});
});
