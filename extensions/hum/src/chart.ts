import type { Kind } from "./schema.ts";

export type Held = {
	readonly unlanded?: readonly string[] | undefined;
	readonly state: string;
	readonly held?: "stuck" | "cap" | undefined;
	readonly why?: string | undefined;
	readonly kind?: Kind;
	readonly agents?: Readonly<Record<string, string>> | undefined;
	readonly visits?: Readonly<Record<string, number>> | undefined;
	readonly taken?: readonly (readonly [string, string])[] | undefined;
	readonly entered?: string | undefined;
	readonly clear?: boolean | undefined;
	readonly pr?: { readonly number: number } | undefined;
	readonly note?: string | undefined;
	readonly log?: readonly string[] | undefined;
	readonly fixRuns?: readonly number[] | undefined;
};

type Path = { visits?: Record<string, number> | undefined; taken?: [string, string][] | undefined; entered?: string | undefined };

export const enter = (run: Path, from: string, states: readonly string[]): void => {
	const visits = (run.visits ??= {});
	const taken = (run.taken ??= []);
	let before = from;

	if (from === "queued") visits.queued = (visits.queued ?? 0) + 1;

	for (const state of states) {
		visits[state] = (visits[state] ?? 0) + 1;

		if (!taken.some(([a, b]) => a === before && b === state)) taken.push([before, state]);
		before = state;
	}

	run.entered = before;
};
