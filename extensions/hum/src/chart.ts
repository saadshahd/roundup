import type { Kind } from "./schema.ts";

export type Held = {
	readonly agent?: string | undefined;
	readonly unlanded?: readonly string[] | undefined;
	readonly endedAt?: number | undefined;
	readonly state: string;
	readonly held?: "stuck" | "cap" | undefined;
	readonly why?: string | undefined;
	readonly pick?: { readonly why: string } | undefined;
	readonly kind?: Kind;
	readonly agents?: Readonly<Record<string, string>> | undefined;
	readonly visits?: Readonly<Record<string, number>> | undefined;
	readonly taken?: readonly (readonly [string, string])[] | undefined;
	readonly entered?: string | undefined;
	readonly clear?: boolean | undefined;
	readonly skips?: Readonly<Record<string, { readonly by: "hum" | "you"; readonly why: string }>> | undefined;
	readonly reviewSkip?: "check" | "approval" | "plain" | undefined;
	readonly ghApproved?: true | undefined;
	readonly draft?: string | undefined;
	readonly waitingChecks?: true | undefined;
	readonly pr?: { readonly number: number; readonly standing?: "checks" | "review" | "merge" | undefined } | undefined;
	readonly issue?: { readonly number: number; readonly prs?: readonly number[] | undefined; readonly waiting?: true | undefined } | undefined;
	readonly stepPr?: { readonly number: number; readonly step: string; readonly standing?: "checks" | "review" | "merge" | undefined } | undefined;
	readonly note?: string | undefined;
	readonly log?: readonly string[] | undefined;
	readonly fixRuns?: readonly number[] | undefined;
	readonly review?: string | undefined;
	readonly talks?: boolean | undefined;
	readonly left?: Readonly<Record<string, number>> | undefined;
	readonly since?: number | undefined;
	readonly failure?: string | undefined;
	readonly own?: true | undefined;
	readonly changed?: { readonly made: readonly string[]; readonly pr?: number | undefined } | undefined;
	readonly parts?: readonly { readonly id: number; readonly answer?: "without" | undefined }[] | undefined;
};

type Path = { visits?: Record<string, number> | undefined; taken?: [string, string][] | undefined; entered?: string | undefined; left?: Record<string, number> | undefined; since?: number | undefined };

export const enter = (run: Path, from: string, states: readonly string[], now: number = Date.now()): void => {
	const left = (run.left ??= {});
	const visits = (run.visits ??= {});
	const taken = (run.taken ??= []);
	let before = from;

	if (from === "queued") visits.queued = (visits.queued ?? 0) + 1;

	for (const state of states) {
		left[before] = now;
		visits[state] = (visits[state] ?? 0) + 1;

		if (!taken.some(([a, b]) => a === before && b === state)) taken.push([before, state]);
		before = state;
	}

	run.entered = before;
	run.since = now;
};
