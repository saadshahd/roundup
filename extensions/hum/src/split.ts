import * as z from "zod";

const Part = z.strictObject({ title: z.string().min(1), body: z.string(), waitsOn: z.array(z.number()).default([]) });

/** What the plan Agent's Pad holds: the parts of a split, each waiting on parts by their place in the list, counting from 1. */
const Listing = z.strictObject({ parts: z.array(Part) });

export type Part = z.infer<typeof Part>;

const FENCE = /```(?:json)?\s*([\s\S]*?)```/;

const listingOf = (text: string): z.infer<typeof Listing> | undefined => {
	const found = Listing.safeParse((() => {
		try {
			return JSON.parse(FENCE.exec(text)?.[1] ?? text);
		} catch {
			return undefined;
		}
	})());

	return found.success ? found.data : undefined;
};

/** The parts the first of `texts` lists, or the reason none can be filed: fewer than two parts, or a part waiting on itself or one listed after it. */
export const partsOf = (texts: readonly string[]): { readonly parts: Part[] } | { readonly refused: string } => {
	const parts = texts.map(listingOf).find((listing) => listing !== undefined)?.parts;

	if (parts === undefined) return { refused: "no Pad of the Todo lists the parts" };

	if (parts.length < 2) return { refused: "a split names at least two parts" };

	for (const [at, part] of parts.entries()) {
		const bad = part.waitsOn.find((place) => !Number.isInteger(place) || place < 1 || place > at);

		if (bad !== undefined) return { refused: `part ${at + 1} (${part.title}) waits on part ${bad}, which is not listed before it` };
	}

	return { parts };
};
