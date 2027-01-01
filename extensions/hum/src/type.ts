import * as z from "zod";
import { Kind } from "./schema.ts";

const name = z.string().min(1);

const WHO = ["You", "Agent", "hum", "GitHub"] as const;

const ENDS = ["merged", "answer"] as const;

export const MAX_FIXES = 3;

export const MAX_PARTS = 5;

const Step = z.strictObject({
	id: name,
	name: z.string(),
	does: z.string(),
	who: z.enum(WHO),
	prompt: z.string().optional(),
	engine: name.optional(),
	model: name.optional(),
	optional: z.string().optional(),
	fails: name.optional(),
	source: z.string().optional(),
	same: z.strictObject({ type: name, step: name }).optional(),
	issue: z.enum(["merged", "filed"]).optional(),
	lands: z.literal(true).optional(),
	edited: z.literal(true).optional(),
});

export type Step = z.infer<typeof Step>;

export const Type = z.strictObject({ name, end: z.enum(ENDS), steps: z.array(Step) });

export type Type = z.infer<typeof Type>;

export type Refusal = { readonly step: string; readonly line: string };

const END_STEP = { merged: "merge", answer: "read" } as const;

const SENDS_BACK = "you";

const FOUND = 0;

const found = (index: number): boolean => index >= FOUND;

export const checkType = (type: Type): Refusal | undefined => {
	const { steps, end } = type;
	const at = (id: string): number => steps.findIndex((step) => step.id === id);
	const label = (index: number): string => steps[index]?.name ?? "";
	const build = at("build");
	const checks = at("checks");
	const review = at("review");
	const merge = at("merge");
	const look = at("look");
	const draft = at("draft");
	const pick = at("pick");
	const last = at(END_STEP[end]);
	const refuse = (index: number, line: string): Refusal => ({ step: steps[index]?.id ?? "", line });
	const missingOrAfter = (index: number, bound: number): boolean => !found(index) || index > bound;
	const unnamed = steps.findIndex((step) => step.name.trim() === "");

	if (found(unnamed)) return refuse(unnamed, "Name the new step first.");

	if (end === "merged") {
		const unreviewed = "This type could merge a PR nobody reviewed. Put Review before Merge.";
		const unchecked = "This type could merge a PR whose checks never ran. Put Checks before Merge.";
		const subject = found(merge) ? merge : steps.length - 1;

		if (missingOrAfter(review, merge)) return refuse(found(review) ? review : subject, unreviewed);

		if (missingOrAfter(checks, merge)) return refuse(found(checks) ? checks : subject, unchecked);
	}

	if (found(review) && steps[review]?.optional !== undefined) return refuse(review, "This type could merge a PR nobody reviewed. Review cannot be optional.");

	if (end === "merged" && !found(build)) return refuse(steps.length - 1, "Nothing builds the change, so there is no PR to merge.");

	if (found(build)) {
		for (const early of [checks, review, look]) if (found(early) && early < build) return refuse(early, `${label(early)} comes before the build, so there is no PR yet.`);

		if (found(draft) && missingOrAfter(pick, build)) return refuse(found(pick) ? pick : draft, "Hum could build a draft you never approved. Put Pick before the build.");
	}

	if (found(pick) && (!found(draft) || draft > pick)) return refuse(pick, "There is no draft to pick from yet. Put the draft before Pick.");

	if (end === "answer" && !found(look)) return refuse(found(last) ? last : steps.length - 1, "Nothing looks into it, so there is no answer to read.");

	if (found(last) && last < steps.length - 1) return refuse(last + 1, `Nothing reaches “${label(last + 1)}”: the Todo ends at ${label(last)}.`);

	for (const [index, step] of steps.entries()) {
		if (step.fails === undefined || step.fails === SENDS_BACK) continue;

		const target = at(step.fails);

		if (!found(target)) return refuse(index, `When “${step.name}” fails, it goes to a step you removed.`);

		if (target >= index) return refuse(index, `When “${step.name}” fails, it goes to a step that comes later.`);
	}

	const promptless = steps.findIndex((step) => step.who === "Agent" && (step.prompt ?? "").trim() === "");

	if (found(promptless)) return refuse(promptless, `“${label(promptless)}” has no prompt, so its Agent has nothing to do.`);

	return undefined;
};

type Node = Kind["machine"]["states"][string];

type Moves = NonNullable<Node["always"]>;

const buttonOf = (step: Step): string => {
	const id = step.id.toLowerCase();
	const name = step.name.toLowerCase();

	if (id === "pick" || name === "pick") return "Use this draft";

	if (id === "look-app" || id === "look-at-it" || name === "look at it in the app") return "Looks right";

	return "Done";
};

const UNSKIPPABLE = new Set(["ask", "draft", "pick", "build", "checks", "look", "merge", "read"]);

export const mayBeSkipped = (step: Step): boolean => step.who !== "GitHub" && (step.optional !== undefined || step.id === "issue" || step.id === "review" || (step.same === undefined && !UNSKIPPABLE.has(step.id)));

const move = (target: string): Moves[number] => ({ target });

const moves = (target: string): Moves => [move(target)];

const modelled = (step: Step, node: Node): Node => {
	if (step.issue !== undefined) node.meta = { ...node.meta, issue: step.issue };

	if (step.lands === true) node.meta = { ...node.meta, lands: true };

	if (mayBeSkipped(step)) node.meta = { ...node.meta, skippable: true };

	if (step.optional !== undefined) node.meta = { ...node.meta, rule: step.optional };

	if (step.name.trim() !== "") node.meta = { ...node.meta, name: step.name.trim() };

	if (step.id === "build" && step.who === "GitHub") node.meta = { ...node.meta, github: true };

	if (step.engine !== undefined) node.engine = step.engine;

	if (step.model !== undefined) node.model = step.model;

	return node;
};

export const kindOf = (type: Type): Kind => {
	const steps = type.steps.filter((step) => step.id !== "ask");
	const buildAt = steps.findIndex((step) => step.id === "build");
	const githubBuild = steps.some((step) => step.id === "build" && step.who === "GitHub");

	const into = (index: number): Moves => {
		const step = steps[index];

		if (step === undefined) return moves("done");

		if (!mayBeSkipped(step)) return moves(step.id);

		return [{ target: steps[index + 1]?.id ?? "done", guard: { type: "skipped", params: { step: step.id } } }, move(step.id)];
	};

	const back = (index: number): string => {
		const step = steps[index];

		if (step?.fails !== undefined && step.fails !== SENDS_BACK) return step.fails;

		return steps[index - 1]?.id ?? "stuck";
	};

	const sendBack = (index: number): Moves => [{ target: "limit", guard: { type: "counted", params: { step: back(index), atLeast: MAX_FIXES } } }, move(back(index))];

	const states: Kind["machine"]["states"] = {};

	for (const [index, step] of steps.entries()) {
		const reach = into(index + 1);

		if (step.who === "You") {
			const interaction = { label: step.name, choices: [{ label: buttonOf(step), event: { type: "go-on" } }], textEvent: "answered" };

			states[step.id] = modelled(step, { on: { "go-on": reach, answered: sendBack(index) }, meta: { interaction } });
		} else if (step.id === "review") {
			states[step.id] = modelled(step, { invoke: { src: "review", onError: moves("stuck") }, on: { approve: reach, "request-changes": sendBack(index), "needs-owner": moves("stuck") } });
		} else if (step.id === "merge") {
			const on: NonNullable<Node["on"]> = { merged: moves("done") };

			if (step.fails !== undefined && step.fails !== SENDS_BACK) on.failed = sendBack(index);

			states[step.id] = { on };
		} else {
			const onError = step.fails === undefined ? moves("stuck") : sendBack(index);
			const node: Node = { invoke: { src: step.id, onDone: reach, onError } };

			if (step.id === "build") node.on = { "needs-split": moves("splitting") };

			states[step.id] = modelled(step, node);

			if (step.lands === true && githubBuild) states[step.id] = { ...node, meta: { ...node.meta, github: true } };
		}
	}

	states.limit = { description: "A limit was passed, so the Todo comes to the user.", on: { answered: moves(steps[0]?.id ?? "stuck") }, meta: { interaction: { label: "Past a limit: say what to do", textEvent: "answered" } } };
	states.stuck = { tags: ["stuck"] };
	states.done = { type: "final", end: type.end };

	if (buildAt >= FOUND) {
		states.splitting = { invoke: { src: "split", onDone: moves("parting"), onError: moves("stuck") } };
		states.parting = { invoke: { src: "parts", onDone: moves(steps[buildAt + 1]?.id ?? "done"), onError: moves("stuck") } };
	}

	const tiers = [
		{ purpose: "build", tier: "standard", effort: "medium" },
		{ purpose: "review", tier: "standard", effort: "medium" },
		{ purpose: "plan", tier: "standard", effort: "high" },
		{ purpose: "fix", tier: "standard", effort: "medium" },
	] satisfies Kind["tiers"];

	return Kind.parse({ tiers, machine: { id: type.name, version: "1", initial: steps[0]?.id ?? "done", states } });
};
