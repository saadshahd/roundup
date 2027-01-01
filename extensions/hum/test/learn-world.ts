import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import type { HistoryAsk } from "../../../packages/contracts/generated/history/HistoryAsk";
import type { HistoryMark } from "../../../packages/contracts/generated/history/HistoryMark";
import type { Github, Pr } from "../src/audit/types.ts";
import { createLearn, type Ended, type Looked } from "../src/learn.ts";
import { createPage } from "../src/setup-page.ts";
import { createTypes, type Store } from "../src/types.ts";
import type { Type } from "../src/type.ts";
import { draftFirst } from "./type-fixtures.ts";

const HOUR = 3_600_000;

export const mark = (kind: HistoryMark["kind"], at: number, number?: number): HistoryMark => (number === undefined ? { kind, at } : { kind, at, number });

const pr = (number: number, createdAt: number, mergedAt: number): Pr => ({ number, createdAt, mergedAt, approved: true, sentBack: 0, folders: ["extensions"], title: undefined });

export const askOf = (todo: number, marks: HistoryMark[], extra: Partial<HistoryAsk> = {}): HistoryAsk => ({ id: `a${todo}`, engine: "claude", start: 0, end: HOUR, title: `Todo ${todo}`, from: "", marks, ...extra });

export const lookedAt = (todo: number): HistoryAsk => askOf(todo, [mark("draft", 10), mark("issue", 20, 1000 + todo), mark("reply", 2500)]);

export const githubOf = (todo: number): Github => ({ prs: new Map([[2000 + todo, pr(2000 + todo, 2000, 3000)]]), issues: new Map([[1000 + todo, [2000 + todo]]]) });

const runOf = (over: Ended = {}): Ended => ({ version: 1, since: 0, ...over });

class Calls {
	readonly marks: number[] = [];
	readonly github: { prs: readonly number[]; issues: readonly number[] }[] = [];
	readonly outside: (number | undefined)[] = [];
}

export const world = async (seeded: readonly Type[] = [draftFirst], over: { marks?: (todo: number) => HistoryAsk | undefined; outside?: HistoryAsk[]; tooLittle?: boolean; github?: () => Promise<Github> } = {}) => {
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

export const end = async (w: Awaited<ReturnType<typeof world>>, todo: number, name = "Draft first", run: Ended = {}) => w.learn.ended(todo, runOf({ version: await w.version(name), ...run }), name, `Todo ${todo}`);

export const endMany = async (w: Awaited<ReturnType<typeof world>>, count: number, name = "Draft first") => {
	for (let todo = 1; todo <= count; todo++) await end(w, todo, name);
};

const listPanel = (): Panel => ({ root: "root", elements: { root: { kind: "stack", children: [] } } });

export const page = async (w: Awaited<ReturnType<typeof world>>) => {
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
