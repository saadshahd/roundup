import type { HistoryAsk } from "../../../packages/contracts/generated/history/HistoryAsk";
import { factsOf, type Base, NAMES, stepsOf } from "./audit/steps.ts";
import type { Github } from "./audit/types.ts";
import { isEnd } from "./editor.ts";
import type { Run } from "./saved.ts";
import type { Step, Type } from "./type.ts";

export type Case = { readonly key: string; readonly title: string; readonly version: number; readonly order: readonly string[]; readonly extra: readonly Step[] };

export type Looked = {
	cases: Record<string, Case[]>;
	out: Record<string, string[]>;
	ended: number;
	read?: number | undefined;
	fit?: number | undefined;
};

export type Proposal = {
	readonly type: string;
	readonly step: Step;
	readonly count: number;
	readonly of: number;
	readonly cases: readonly Case[];
	readonly order: readonly string[];
	readonly flying: readonly string[];
};

export type Ended = Pick<Run, "version" | "since" | "pr" | "stepPrs" | "replies" | "skips" | "skipped">;

export type Line = { readonly text: string; readonly day?: string; readonly open?: true };

export type LearnHost = {
	readonly load: () => Promise<Looked>;
	readonly save: (state: Looked) => Promise<void>;
	readonly types: () => Promise<readonly { readonly type: Type; readonly version: number }[]>;
	readonly marks: (todo: number) => Promise<HistoryAsk | undefined>;
	readonly outside: (since: number | undefined) => Promise<readonly HistoryAsk[]>;
	readonly github: (prs: readonly number[], issues: readonly number[]) => Promise<Github>;
	readonly add: (type: Type) => Promise<void>;
	readonly undo: (name: string) => Promise<boolean>;
	readonly inFlight: (name: string) => Promise<readonly string[]>;
	readonly tooLittle: () => Promise<boolean>;
	readonly now: () => number;
};

const MIN_CASES = 5;

const FIT_AFTER = 20;

const EMPTY: Looked = { cases: {}, out: {}, ended: 0 };

const baseOf = (type: Type): Base => (type.end === "answer" ? "find" : type.steps.some((step) => step.id === "draft") ? "draft" : "change");

const numbers = (ask: HistoryAsk, kind: "issue" | "pr"): number[] => ask.marks.flatMap((mark) => (mark.kind === kind && mark.number !== undefined && mark.number !== null ? [mark.number] : []));

const unique = (all: readonly number[]): number[] => [...new Set(all)];

const caseOf = (type: Type, version: number, key: string, ask: HistoryAsk, github: Github | undefined): Case => {
	const counted = stepsOf(baseOf(type), type.name, [factsOf({ ask, place: baseOf(type) }, github)], github !== undefined).type.steps;
	const extra = counted.filter((step) => !type.steps.some((one) => one.id === step.id));

	return { key, title: ask.title.trim() || key, version, order: counted.map((step) => step.id), extra };
};

const withRun = (ask: HistoryAsk | undefined, id: number, run: Ended, title: string, now: number): HistoryAsk => {
	const own = unique([...(run.pr === undefined ? [] : [run.pr.number]), ...(run.stepPrs ?? []).map((one) => one.number)]);
	const at = run.since ?? 0;
	const base: HistoryAsk = ask ?? { id: `todo-${id}`, engine: "hum", start: at, end: now, title, from: "", marks: [] };
	const had = new Set(numbers(base, "pr"));

	return {
		...base,
		marks: [
			...base.marks,
			...own.filter((number) => !had.has(number)).map((number) => ({ kind: "pr" as const, at, number })),
			...(run.replies ?? []).map((reply) => ({ kind: "reply" as const, at: reply })),
		],
	};
};

const insertAt = (type: Type, step: Step, order: readonly string[]): Type => {
	const later = order.slice(order.indexOf(step.id) + 1);
	const before = type.steps.findIndex((one) => later.includes(one.id));
	const end = type.steps.findIndex(isEnd);
	const at = before >= 0 ? before : end >= 0 ? end : type.steps.length;
	const steps = type.steps.slice();

	steps.splice(at, 0, step);

	return { ...type, steps };
};

export const createLearn = (host: LearnHost) => {
	let kept: Looked | undefined;

	const state = async (): Promise<Looked> => (kept ??= { ...EMPTY, ...(await host.load()) });

	const write = async (next: Looked): Promise<void> => {
		kept = next;
		await host.save(next);
	};

	const proposal = async (): Promise<Proposal | undefined> => {
		const now = await state();
		let best: Proposal | undefined;

		for (const { type, version } of await host.types()) {
			const cases = (now.cases[type.name] ?? []).filter((one) => one.version === version);

			if (cases.length < MIN_CASES) continue;

			const held = new Map<string, Case[]>();

			for (const one of cases) for (const step of one.extra) held.set(step.id, [...(held.get(step.id) ?? []), one]);

			for (const [id, having] of held) {
				const step = having[0]?.extra.find((one) => one.id === id);

				if (step === undefined || having.length * 2 <= cases.length || (now.out[type.name] ?? []).includes(id)) continue;

				if (best === undefined || having.length > best.count) best = { type: type.name, step, count: having.length, of: cases.length, cases: having, order: having[0]?.order ?? [], flying: [] };
			}
		}

		return best === undefined ? undefined : { ...best, flying: await host.inFlight(best.type) };
	};

	const settle = async (now: Looked): Promise<void> => {
		if (now.ended >= FIT_AFTER && (await proposal()) === undefined && !(await host.tooLittle())) await write({ ...now, ended: 0, fit: host.now() });
		else await write(now);
	};

	const ended = async (id: number, run: Ended, name: string, title: string): Promise<void> => {
		const found = (await host.types()).find((one) => one.type.name === name);

		if (found === undefined || run.version === undefined) return;

		const now = await state();

		if (run.version !== found.version || Object.keys(run.skips ?? {}).length > 0 || (run.skipped?.length ?? 0) > 0) return settle({ ...now, ended: now.ended + 1 });

		let one: Case;

		try {
			const ask = await host.marks(id);
			const whole = withRun(ask, id, run, title, host.now());
			const prs = unique(numbers(whole, "pr"));
			const issues = unique(numbers(whole, "issue"));
			const github = prs.length + issues.length === 0 ? undefined : await host.github(prs, issues);

			one = caseOf(found.type, found.version, String(id), whole, github);
		} catch {
			return;
		}

		const rest = (now.cases[name] ?? []).filter((other) => other.key !== one.key);

		await settle({ ...now, ended: now.ended + 1, cases: { ...now.cases, [name]: [...rest, one] } });
	};

	const again = async (): Promise<void> => {
		const now = await state();
		const types = await host.types();
		const asks = (await host.outside(now.read)).filter((ask) => ask.todo === undefined || ask.todo === null);

		const placed = asks.flatMap((ask) => {
			const place: Base | undefined = ask.marks.some((mark) => mark.kind === "draft") ? "draft" : ask.marks.some((mark) => mark.kind === "issue" || mark.kind === "pr") ? "change" : undefined;
			const found = place === undefined ? undefined : types.find((one) => one.type.name === NAMES[place]);

			return found === undefined ? [] : [{ ask, found }];
		});

		let github: Github | undefined;

		const prs = unique(placed.flatMap(({ ask }) => numbers(ask, "pr")));
		const issues = unique(placed.flatMap(({ ask }) => numbers(ask, "issue")));

		try {
			if (prs.length + issues.length > 0) github = await host.github(prs, issues);
		} catch {
			return;
		}

		const cases = { ...now.cases };

		for (const { ask, found } of placed) {
			const name = found.type.name;
			const one = caseOf(found.type, found.version, ask.id, ask, github);

			cases[name] = [...(cases[name] ?? []).filter((other) => other.key !== one.key), one];
		}

		await write({ ...now, cases, read: host.now(), ended: now.ended });
		const settled = await state();

		await write((await proposal()) === undefined ? { ...settled, ended: 0, fit: host.now() } : { ...settled, fit: undefined });
	};

	return {
		ended,
		proposal,
		again,
		stamp: async (): Promise<void> => void (await write({ ...(await state()), read: host.now(), ended: 0, fit: undefined })),
		line: async (): Promise<Line | undefined> => {
			const now = await state();

			if ((await proposal()) !== undefined) return undefined;

			if (now.fit !== undefined) return { text: "Your types still fit", day: new Date(now.fit).toLocaleDateString("en-US", { month: "long", day: "numeric" }) };

			return now.ended >= FIT_AFTER && (await host.tooLittle()) ? { text: "Hum has enough to look again", open: true } : undefined;
		},
		add: async (one: Proposal): Promise<void> => {
			const found = (await host.types()).find((entry) => entry.type.name === one.type);

			if (found !== undefined) await host.add(insertAt(found.type, one.step, one.order));
		},
		undoAdd: (one: Proposal): Promise<boolean> => host.undo(one.type),
		leave: async (one: Proposal): Promise<void> => {
			const now = await state();

			await write({ ...now, out: { ...now.out, [one.type]: [...(now.out[one.type] ?? []), one.step.id] } });
		},
		unleave: async (one: Proposal): Promise<void> => {
			const now = await state();

			await write({ ...now, out: { ...now.out, [one.type]: (now.out[one.type] ?? []).filter((id) => id !== one.step.id) } });
		},
	};
};

export type Learn = ReturnType<typeof createLearn>;
