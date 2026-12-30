import { isDeepStrictEqual } from "node:util";
import { checkType, type Refusal, type Step, type Type } from "./type.ts";

const END_IDS = ["merge", "read"];

const FIXED = ["build", "checks", "pick", "draft", "look"];

export type Field = "name" | "who" | "prompt" | "engine" | "model" | "optional" | "fails";

export const isEnd = (step: Step): boolean => END_IDS.includes(step.id);

export const canBeOptional = (step: Step, end: Type["end"]): boolean => !isEnd(step) && !FIXED.includes(step.id) && !(end === "answer" && step.id === "look");

export const canMove = (step: Step): boolean => step.id !== "ask" && !isEnd(step);

const index = (type: Type, id: string): number => type.steps.findIndex((step) => step.id === id);

const edit = (type: Type, id: string, change: (step: Step) => Step): Type => ({ ...type, steps: type.steps.map((step) => (step.id === id ? { ...change(step), edited: true as const } : step)) });

export const moved = (type: Type, id: string, by: -1 | 1): Type => {
	const at = index(type, id);
	const step = type.steps[at];
	const other = type.steps[at + by];

	if (step === undefined || other === undefined || !canMove(step) || other.id === "ask") return type;

	const steps = type.steps.slice();

	steps[at] = { ...other };
	steps[at + by] = { ...step, edited: true };

	return { ...type, steps };
};

export const removed = (type: Type, id: string): Type => {
	const step = type.steps.find((one) => one.id === id);

	return step === undefined || isEnd(step) || step.id === "ask" ? type : { ...type, steps: type.steps.filter((one) => one.id !== id) };
};

export const added = (type: Type, who: "Agent" | "You"): Type => {
	const taken = new Set(type.steps.map((step) => step.id));
	let n = 1;

	while (taken.has(`step-${n}`)) n++;

	const fresh: Step = { id: `step-${n}`, name: "", does: "", who, fails: "you", edited: true };
	const at = type.steps.findIndex(isEnd);
	const steps = type.steps.slice();

	steps.splice(at < 0 ? steps.length : at, 0, who === "Agent" ? { ...fresh, prompt: "" } : fresh);

	return { ...type, steps };
};

export const set = (type: Type, id: string, field: Field, value: string): Type =>
	edit(type, id, (step) => {
		if (field === "who") return value === "You" ? { ...step, who: "You" } : { ...step, who: "Agent", prompt: step.prompt ?? "" };

		if (field === "name") return { ...step, name: value, does: step.does === "" || step.does === step.name ? value : step.does };

		if (field === "optional") return { ...step, optional: value };

		const next: Step = { ...step };

		delete next[field];

		if (value !== "") next[field] = value;

		return next;
	});

export const tick = (type: Type, id: string, on: boolean): Type => edit(type, id, (step) => {
	const { optional: _gone, ...rest } = step;

	return on ? { ...rest, optional: step.optional ?? "" } : rest;
});

export const changed = (saved: Type, draft: Type): boolean => !isDeepStrictEqual(saved, draft);

export const refusal = (draft: Type): Refusal | undefined => {
	const end = draft.steps.find(isEnd);

	if (end !== undefined && end.optional !== undefined) return { step: end.id, line: `${end.name} cannot be optional.` };

	const stuck = draft.steps.find((step) => !canBeOptional(step, draft.end) && step.optional !== undefined);

	if (stuck !== undefined && stuck.id !== "review") return { step: stuck.id, line: `${stuck.name} cannot be optional.` };

	return checkType(draft);
};
