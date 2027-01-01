import type { Found, Github, Row } from "./types.ts";
import { factsOf } from "./steps.ts";

const EVERY = 10;

const MOST_HELD = 80;

const STEP_OF = new Map([["issue", "issue"], ["draft", "draft"], ["pad", "pad"]]);

type Held = { readonly held: Row[]; readonly kept: Row[] };

type Trial = { readonly tried: number; readonly fit: number };

export const heldOut = (rows: readonly Row[]): Held => {
	const held: Row[] = [];
	const kept: Row[] = [];

	for (const [index, row] of rows.entries()) (index % EVERY === EVERY - 1 && held.length < MOST_HELD ? held : kept).push(row);

	return { held, kept };
};

const fits = (row: Row, types: readonly Found[], github: Github | undefined): boolean => {
	if (row.place === undefined || row.place === "none") return false;

	const end = row.place === "find" ? "answer" : "merged";
	const facts = factsOf(row, github);
	const wanted = row.ask.marks.flatMap((mark) => (mark.kind === "reply" ? (facts.looked ? ["look-app"] : []) : STEP_OF.has(mark.kind) ? [STEP_OF.get(mark.kind) ?? ""] : []));

	return types.some(({ type }) => {
		if (type.end !== end) return false;

		let at = 0;

		for (const id of wanted) {
			const found = type.steps.findIndex((step, index) => index >= at && step.id === id);

			if (found < 0) return false;

			at = found;
		}

		return true;
	});
};

export const tried = (held: readonly Row[], types: readonly Found[], github: Github | undefined): Trial => {
	const asked = held.filter((row) => row.place !== undefined);

	return { tried: asked.length, fit: asked.filter((row) => fits(row, types, github)).length };
};
