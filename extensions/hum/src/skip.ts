import type { Kind } from "./schema.ts";

export type Skip = { readonly by: "hum" | "you"; readonly why: string };

export type ReviewSkip = "check" | "approval" | "plain";

export const I_MERGED = "I merged it";

export const NO_REASON = "No reason given";

const stepsOf = (kind: Kind): string[] => Object.keys(kind.machine.states).slice(0, Object.keys(kind.machine.states).indexOf("limit"));

export const reviewState = (kind: Kind): string | undefined => Object.entries(kind.machine.states).find(([, node]) => node.invoke?.src === "review")?.[0];

type Where = { readonly kind: Kind; readonly state: string; readonly visits?: Readonly<Record<string, number>> | undefined };

type Marked = Where & { skipped?: string[] | undefined; skips?: Record<string, Skip> | undefined; reviewSkip?: ReviewSkip | undefined };

export const started = (run: Where, state: string): boolean => run.state === state || (run.visits?.[state] ?? 0) > 0;

export const skippableNow = (run: Where, state: string): boolean => run.kind.machine.states[state]?.meta?.skippable === true && !started(run, state);

export const passed = (run: Where, state: string): boolean => {
	const order = stepsOf(run.kind);
	const at = order.indexOf(state);

	return order.some((other, index) => index > at && started(run, other));
};

export const mark = (run: Marked, state: string, skip: Skip): void => {
	run.skipped = [...new Set([...(run.skipped ?? []), state])];
	run.skips = { ...run.skips, [state]: skip };
};

export const putBack = (run: Marked, state: string): boolean => {
	if (run.skips?.[state]?.by !== "you" || passed(run, state)) return false;

	run.skipped = (run.skipped ?? []).filter((one) => one !== state);
	delete run.skips[state];

	if (state === reviewState(run.kind)) run.reviewSkip = undefined;

	return true;
};

export const holdsMerge = (run: { readonly reviewSkip?: ReviewSkip | undefined; readonly ghApproved?: true | undefined }): boolean => run.reviewSkip === "approval" && run.ghApproved !== true;

export type SkipAsk = { readonly step: string; readonly warning?: string | undefined };

export const askIds = (todo: number) => ({ warning: `skip-${todo}-warning`, why: `skip-${todo}-why`, go: `skip-${todo}-go`, cancel: `skip-${todo}-cancel`, bar: `skip-${todo}-bar` });

export const orderOf = (kind: Kind, state: string): number => stepsOf(kind).indexOf(state);
