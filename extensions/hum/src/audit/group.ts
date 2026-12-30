import type { Found, Github, Row } from "./types.ts";
import { type Base, draftSkill, factsOf, NAMES, stepsOf } from "./steps.ts";

const MIN_ASKS = 10;

const MIN_PLACED = 50;

const PERCENT = 20;

const MAX_SKILLS = 2;

const MAX_EXAMPLES = 3;

const BASES: readonly Base[] = ["change", "draft", "find"];

const bound = (placed: number): number => Math.max(MIN_ASKS, Math.ceil(placed / PERCENT));

const skillsOf = (row: Row): string[] => [...new Set(row.ask.marks.flatMap((mark) => (mark.kind === "skill" && mark.name !== undefined && mark.name !== null && !(row.place === "draft" && draftSkill(row.ask, mark)) ? [mark.name] : [])))];

const foundOf = (base: Base, name: string, rows: readonly Row[], github: Github | undefined, skill?: string): Found => {
	const all = rows.map((row) => factsOf(row, github));
	const { type, times } = stepsOf(base, name, all, github !== undefined, skill);
	const withPr = all.filter((facts) => facts.asked > 0).length;
	const merged = all.filter((facts) => facts.prs.some((pr) => pr.mergedAt !== undefined));
	const landed = merged.filter((facts) => facts.prs.filter((pr) => pr.mergedAt !== undefined).every((pr) => pr.approved));

	const examples = all.flatMap((facts) => {
		const title = facts.ask.title.trim() || facts.prs.find((pr) => pr.title !== undefined)?.title;
		const pr = facts.prs[0]?.number;

		return title === undefined ? [] : [pr === undefined ? { title } : { title, pr }];
	}).slice(0, MAX_EXAMPLES);

	return { type, asks: rows.length, times, issues: rows.filter((row) => row.ask.marks.some((mark) => mark.kind === "issue")).length, examples, withPr: github === undefined ? undefined : withPr, merged: github === undefined ? undefined : merged.length, landed: github === undefined ? undefined : landed.length };
};

const typeOfGroup = (base: Base, rows: readonly Row[], placed: number, github: Github | undefined): Found[] => {
	const need = bound(placed);
	const counts = new Map<string, number>();

	for (const row of rows) for (const skill of skillsOf(row)) counts.set(skill, (counts.get(skill) ?? 0) + 1);

	const ranked = [...counts.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
	let rest = rows;
	const made: { readonly skill: string; readonly rows: Row[] }[] = [];

	for (const [skill, size] of ranked) {
		if (made.length === MAX_SKILLS) break;

		if (size < MIN_ASKS || size * PERCENT < rows.length) continue;

		const taken = rest.filter((row) => skillsOf(row).includes(skill));

		if (taken.length < MIN_ASKS || rest.length - taken.length < need) continue;

		made.push({ skill, rows: taken });
		rest = rest.filter((row) => !taken.includes(row));
	}

	return [foundOf(base, NAMES[base], rest, github), ...made.map((one) => foundOf(base, one.skill, one.rows, github, one.skill))];
};

type Grouped = { readonly types: Found[]; readonly placed: number };

export const groupsOf = (rows: readonly Row[], github: Github | undefined): Grouped => {
	const placed = rows.filter((row) => row.place !== undefined).length;
	const types: Found[] = [];

	if (placed < MIN_PLACED) return { types, placed };

	for (const base of BASES) {
		const group = rows.filter((row) => row.place === base);

		if (group.length >= MIN_ASKS && group.length * PERCENT >= placed) types.push(...typeOfGroup(base, group, placed, github));
	}

	return { types, placed };
};

export const littleOf = (placed: number, github: Github | undefined): Found => {
	const { type } = stepsOf("change", NAMES.change, [], github !== undefined);

	return { type: { ...type, steps: type.steps.filter((step) => step.id !== "issue") }, asks: placed, times: {}, issues: 0, examples: [], withPr: undefined, merged: undefined, landed: undefined };
};
