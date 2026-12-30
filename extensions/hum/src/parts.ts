import type { PartRecord } from "./saved.ts";

export type Ends = {
	readonly listed: ReadonlyMap<number, { readonly done: boolean; readonly mine: boolean }>;
	readonly landed: ReadonlySet<number>;
	readonly unreviewed: ReadonlySet<number>;
	readonly stopped: ReadonlySet<number>;
};

export const causeOf = (id: number, ends: Ends): string | undefined => {
	if (ends.landed.has(id)) return undefined;

	if (ends.unreviewed.has(id)) return "merged without a review";

	if (ends.stopped.has(id)) return "was dropped";

	const found = ends.listed.get(id);

	if (found === undefined) return "was deleted";

	if (found.done) return "was completed by hand";

	return found.mine ? undefined : "was given to someone else";
};

export const waitsOn = (parts: readonly Pick<PartRecord, "id" | "answer">[], landed: ReadonlySet<number>): number => parts.filter((part) => part.answer === undefined && !landed.has(part.id)).length;

export const unansweredEnd = (parts: readonly PartRecord[], ends: Ends): { readonly part: PartRecord; readonly cause: string } | undefined => {
	for (const part of parts) {
		const cause = part.answer === undefined ? causeOf(part.id, ends) : undefined;

		if (cause !== undefined) return { part, cause };
	}

	return undefined;
};

export const questionOf = (part: PartRecord, cause: string, onBase: boolean): { readonly text: string; readonly choices: readonly string[] } => {
	const text = `Part "${part.title}" (#${part.id}) ${cause}.`;

	return onBase ? { text: `${text} Its change is on the base.`, choices: ["Go on with it", "Run it again", "Stop"] } : { text, choices: ["Go on without it", "Run it again", "Stop"] };
};

export const accounted = (parts: readonly PartRecord[] | undefined, landed: ReadonlySet<number>, unreviewed: ReadonlySet<number>): boolean =>
	parts === undefined || parts.every((part) => part.answer !== undefined || landed.has(part.id) || unreviewed.has(part.id));
