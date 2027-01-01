import type { Audit } from "./audit/types.ts";
import type { Kind } from "./schema.ts";
import type { Run, Tally } from "./saved.ts";
import { stepOf } from "./path.ts";

export type Entry = Tally[string];

const USUAL_FROM = 5;

const LATE_FROM = 10;

const KEEP = 200;

const MINUTE = 60_000;

const sorted = (all: readonly number[]): number[] => all.toSorted((a, b) => a - b);

export const medianOf = (all: readonly number[]): number => {
	const each = sorted(all);
	const mid = Math.floor(each.length / 2);

	return each.length % 2 === 1 ? (each[mid] ?? 0) : ((each[mid - 1] ?? 0) + (each[mid] ?? 0)) / 2;
};

const lasts = (ms: number): string => {
	const minutes = Math.max(1, Math.round(ms / MINUTE));

	return minutes < 60 ? `${minutes} min` : minutes % 60 === 0 ? `${minutes / 60} h` : `${Math.floor(minutes / 60)} h ${minutes % 60} min`;
};

export const usualTotal = (entry: Entry | undefined): string | undefined => (entry?.total !== undefined && entry.total.length >= USUAL_FROM ? `${lasts(medianOf(entry.total))} is usual` : undefined);

export const usualStep = (entry: Entry | undefined, step: string): string | undefined => {
	const times = entry?.steps?.[step];

	return times !== undefined && times.length >= USUAL_FROM ? lasts(medianOf(times)) : undefined;
};

export const isLate = (entry: Entry | undefined, step: string, elapsed: number): boolean => {
	const times = entry?.steps?.[step];

	return times !== undefined && times.length >= LATE_FROM && times.filter((one) => one < elapsed).length * 10 >= times.length * 9;
};

const userStep = (run: Run, state: string): boolean => {
	const node = run.kind.machine.states[state];

	return node === undefined || node.tags?.includes("talk") === true || (node.invoke === undefined && node.on?.merged === undefined);
};

const timesOf = (run: Run) => {
	const steps = new Map<string, number>();

	for (const [from, to] of run.taken ?? []) {
		const name = stepOf(run.kind, to);
		const end = run.left?.[to];
		const start = run.left?.[from];

		if (name === undefined || userStep(run, to) || end === undefined || start === undefined || steps.has(name)) continue;

		steps.set(name, Math.max(0, end - start - (run.waited?.[to] ?? 0)));
	}

	const began = run.left?.queued;

	return { steps, total: began === undefined ? undefined : Math.max(0, (run.endedAt ?? Date.now()) - began) };
};

export const addTimes = (entry: Entry | undefined, run: Run) => {
	const { steps, total } = timesOf(run);
	const joined = new Map(Object.entries(entry?.steps ?? {}));

	for (const [name, ms] of steps) joined.set(name, [...(joined.get(name) ?? []), ms].slice(-KEEP));

	return { steps: Object.fromEntries(joined), total: total === undefined ? (entry?.total ?? []) : [...(entry?.total ?? []), total].slice(-KEEP) };
};

export const joinPast = (own: Tally, found: Audit | undefined): Tally => {
	if (found === undefined) return own;

	const joined = new Map(Object.entries(own));

	for (const one of found.types) {
		const name = one.type.name;
		const was = joined.get(name) ?? { ended: 0, landed: 0 };
		const steps = new Map(Object.entries(was.steps ?? {}));

		for (const [id, times] of Object.entries(one.times)) {
			const named = one.type.steps.find((step) => step.id === id)?.name;

			if (named !== undefined) steps.set(named, [...(steps.get(named) ?? []), ...times]);
		}

		joined.set(name, { ...was, ended: was.ended + (one.withPr ?? 0), landed: was.landed + (one.landed ?? 0), steps: Object.fromEntries(steps) });
	}

	return Object.fromEntries(joined);
};

export const resumed = (run: Run | undefined): void => {
	if (run?.askedAt === undefined) return;

	run.waited = { ...run.waited, [run.state]: (run.waited?.[run.state] ?? 0) + Date.now() - run.askedAt };
	run.askedAt = undefined;
};

const lateOf = (runs: ReadonlyMap<number, Run>, held: (id: number) => boolean, past: Tally, nameOf: (kind: Kind) => string): Map<number, string> => {
	const now = Date.now();
	const found = new Map<number, string>();

	for (const [id, run] of runs) {
		const node = run.kind.machine.states[run.state];
		const step = stepOf(run.kind, run.state);

		if (step === undefined || run.since === undefined || held(id) || node?.tags?.includes("talk") === true || (node?.invoke === undefined && node?.on?.merged === undefined)) continue;

		if (isLate(past[nameOf(run.kind)], step, now - run.since - (run.waited?.[run.state] ?? 0))) found.set(id, step);
	}

	return found;
};

export const createLate = (runs: ReadonlyMap<number, Run>, held: (id: number) => boolean, past: () => Promise<Tally>, nameOf: (kind: Kind) => string, redraw: () => Promise<void>) => {
	let drawn = new Map<number, string>();

	const now = async (): Promise<Map<number, string>> => lateOf(runs, held, await past(), nameOf);

	return {
		take: async (): Promise<Map<number, string>> => (drawn = await now()),
		check: async (): Promise<void> => {
			const found = await now();

			if ([...found.keys()].some((id) => !drawn.has(id))) await redraw();
			else drawn = found;
		},
	};
};
