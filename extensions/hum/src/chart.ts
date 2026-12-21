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
};

type Path = { visits?: Record<string, number> | undefined; taken?: [string, string][] | undefined; entered?: string | undefined };

/** HU117: the run enters `states` one after the other from `from`: each is counted, each arrow taken is kept once, and the last state is `entered`; `queued` is counted at the first. */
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
