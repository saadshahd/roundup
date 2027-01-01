import type { PanelAction } from "../../../packages/contracts/generated/extension/PanelAction";
import type { FactLine } from "../../../packages/contracts/generated/extension_board/FactLine";
import type { PathAt } from "../../../packages/contracts/generated/extension_board/PathAt";
import type { PathStep } from "../../../packages/contracts/generated/extension_board/PathStep";
import type { Held } from "./chart.ts";
import { alwaysStep, interactionOf, isTyped, nextStep } from "./machine.ts";
import type { Kind } from "./schema.ts";
import { askIds, orderOf, passed, type SkipAsk, skippableNow } from "./skip.ts";
import { fixesSinceAnswer } from "./steps.ts";

const two = (n: number): string => String(n).padStart(2, "0");

const stamp = (at: number): string => {
	const day = new Date(at);

	return `${day.getUTCDate()} ${day.toLocaleDateString("en-US", { month: "short", timeZone: "UTC" })} ${two(day.getUTCHours())}:${two(day.getUTCMinutes())}`;
};

const STEP_OF_SOURCE = new Map<string, string>([["ideate", "Talk"], ["shape", "Talk"], ["plan", "Plan"], ["plan-after-talk", "Plan"], ["split", "Plan"], ["parts", "Parts"], ["build", "Build"], ["repro", "Build"], ["confirm", "Build"], ["fix", "Build"], ["checks", "Checks"], ["bug-gone", "Checks"], ["shows-bug", "Checks"], ["review", "Review"]]);

const ENDS_UNREVIEWED = "Then the Todo ends as “Merged, not reviewed”";

const SUCCESS = ["agreed", "plan-ready", "approve", "owner-approved", "go-on", "window-passed", "answered", "merged"];

const plain = (state: string): string => {
	const words = state.replaceAll("-", " ");

	return `${words.charAt(0).toUpperCase()}${words.slice(1)}`;
};

export const stepOf = (kind: Kind, state: string): string | undefined => {
	const node = kind.machine.states[state];

	if (node === undefined || node.type === "final") return undefined;

	if (node.invoke !== undefined) return STEP_OF_SOURCE.get(node.invoke.src) ?? node.meta?.name ?? plain(state);

	const interaction = interactionOf(kind, state);

	if (interaction !== undefined) return interaction.choices === undefined ? undefined : interaction.choices.some((choice) => choice.event.type === "owner-approved") ? "Review" : isTyped(kind) && state === "pick" ? "Your pick" : node.meta?.name ?? plain(state);

	return node.on?.merged === undefined ? undefined : "Merge";
};

const doneBy = (kind: Kind, states: readonly string[], name: string): PathAt => {
	if (states.some((at) => interactionOf(kind, at)?.choices !== undefined)) return { kind: "you" };

	return { kind: "label", text: name === "Review" ? "Reviewer" : name === "Checks" || name === "Merged" || name === "Merge" ? "GitHub" : "Agent" };
};

const onward = (kind: Kind, held: Held, state: string): string | undefined => {
	const node = kind.machine.states[state];
	const guards = { touched: () => [], talks: held.talks === true, clear: held.clear, review: held.review, alone: held.parts !== undefined && (held.fixRuns?.length ?? 0) === 0 && held.own !== true };

	if (node?.invoke?.onDone !== undefined) return nextStep(kind, state, "done", guards);

	const event = SUCCESS.find((name) => node?.on?.[name] !== undefined);

	return event === undefined ? alwaysStep(kind, state, guards) : nextStep(kind, state, event, guards);
};

const aheadOf = (kind: Kind, held: Held, from: string): string[] => {
	const seen = new Set<string>([from]);
	const states: string[] = [];

	for (let at = onward(kind, held, from); at !== undefined && !seen.has(at) && kind.machine.states[at]?.type !== "final"; at = onward(kind, held, at)) {
		seen.add(at);
		states.push(at);
	}

	return states;
};

export const hasStep = (kind: Kind, held: Held, state: string | undefined, name: string): boolean => {
	const chain = (held.taken ?? []).flatMap(([from, to]) => [from, to]);

	return [...chain, ...(state === undefined ? [] : [state, ...aheadOf(kind, held, state)])].some((each) => stepOf(kind, each) === name);
};

export const merges = (kind: Kind): boolean => Object.values(kind.machine.states).some((node) => node.on?.merged !== undefined);

type Raw = { state: string; name: string; mark: PathStep["mark"] };

export type PathInput = {
	readonly partOf?: { readonly at: number; readonly of: number; readonly parent: number } | undefined;
	readonly todo: number;
	readonly kind: Kind;
	readonly held: Held;
	readonly state: string | undefined;
	readonly done: boolean;
	readonly turn: "stuck" | "you" | "agent" | "hum" | undefined;
	readonly question: string | undefined;
	readonly link: string | undefined;
	readonly skipAsk?: SkipAsk | undefined;
	readonly usual?: string | undefined;
	readonly late?: boolean | undefined;
};

const open = (agent: string): PanelAction => ({ name: "open", args: {}, open: { agent } });

const mergeNote = (held: Held): string | undefined => {
	const standing = held.pr?.standing;

	return standing === "checks" ? "Waits for GitHub's checks" : standing === "review" ? "Waits for a review on GitHub" : standing === "merge" ? "Waits for GitHub to merge it" : undefined;
};

export const pathOf = ({ todo, kind, held, state, done, turn, question, link, partOf, skipAsk, usual, late }: PathInput): PathStep[] => {
	const chain = (held.taken ?? []).flatMap(([from, to], index) => (index === 0 ? [from, to] : [to]));
	const cut = state === undefined ? -1 : chain.lastIndexOf(state);
	const before = done ? chain : cut < 0 ? [] : chain.slice(0, cut);
	const raws: Raw[] = [];

	const push = (at: string, mark: PathStep["mark"]): void => {
		const name = stepOf(kind, at);

		if (name !== undefined) raws.push({ state: at, name, mark });
	};

	for (const at of before) push(at, "done");

	if (!done && state !== undefined) {
		const mark = turn === "stuck" ? "failed" : turn === "you" ? "now-yours" : "now";

		if (stepOf(kind, state) === undefined) {
			const last = raws.at(-1);

			if (last !== undefined) last.mark = turn === "stuck" ? "failed" : turn === "you" ? "now-yours" : "now";
		} else push(state, mark);

		for (const at of aheadOf(kind, held, state)) push(at, "next");
	}

	for (const state of Object.keys(held.skips ?? {})) {
		const name = stepOf(kind, state);
		const later = raws.findIndex((raw) => orderOf(kind, raw.state) > orderOf(kind, state));

		if (name !== undefined) raws.splice(later < 0 ? raws.length : later, 0, { state, name, mark: "skipped" });
	}

	const fixes = fixesSinceAnswer(held);
	const steps: PathStep[] = [];
	const groups: Raw[][] = [];

	for (const raw of raws) {
		const last = groups.at(-1);

		if (last?.at(-1)?.name === raw.name) last.push(raw);
		else groups.push([raw]);
	}

	const asked = held.left?.queued;

	const first: PathStep = { mark: "done", name: "Asked" };

	if (asked !== undefined) first.at = { kind: "label", text: stamp(asked) };

	const notes = [...(partOf === undefined ? [] : [`Part ${partOf.at} of ${partOf.of} of #${partOf.parent}`]), ...(usual === undefined ? [] : [usual])];

	if (notes.length > 0) first.note = notes.join(". ");

	steps.push(first);

	for (const group of groups) {
		const last = group.findLast((raw) => raw.mark !== "next") ?? group.at(-1);

		if (last === undefined) continue;

		const name = done && last.name === "Merge" ? "Merged" : last.name;
		const agent = [...group].reverse().map((raw) => held.agents?.[raw.state]).find((id) => id !== undefined);
		const step: PathStep = { mark: last.mark, name };

		if (last.mark === "done") step.at = doneBy(kind, group.map((raw) => raw.state), name);
		else if (last.mark === "now") step.at = late === true ? { kind: "label", text: "late" } : { kind: "now" };
		else if (last.mark === "now-yours") step.at = { kind: "you" };

		if (agent !== undefined && last.mark !== "next") step.action = open(agent);

		if (name === "Build" && group.some((raw) => raw.state !== undefined && kind.machine.states[raw.state]?.invoke?.src === "fix") && fixes > 0) step.note = `Sent back ${fixes === 1 ? "once" : `${fixes} times`}${held.failure === undefined ? "" : `: ${held.failure}`}`;

		const goesOn = name === "Build" && held.changed?.pr !== undefined && last.mark !== "done" ? `#${held.changed.pr}` : undefined;

		if (goesOn !== undefined) step.note = `Goes on from ${goesOn}`;

		if (name === "Build" && held.issue !== undefined && last.mark !== "done") step.note = [`Waits for GitHub to build Issue #${held.issue.number}`, ...(held.issue.prs?.length ? [`Pull requests ${held.issue.prs.map((number) => `#${number}`).join(", ")}`] : [])].join(". ");

		if (held.stepPr !== undefined && last.state === held.stepPr.step) step.note = [`Pull request #${held.stepPr.number}`, mergeNote({ ...held, pr: held.stepPr }) ?? "Waits for GitHub"].join(": ");

		if (held.parts !== undefined && (name === "Plan" || name === "Parts") && last.mark !== "next") step.note = `Split into ${held.parts.length} parts`;

		if (held.draft !== undefined && isTyped(kind) && (last.state === "draft" || last.state === "pick") && last.mark !== "next") step.file = { text: "Draft", path: held.draft };

		if (name === "Build" && isTyped(kind) && link !== undefined && held.pr !== undefined) {
			if (step.note === `Goes on from ${goesOn}`) {
				step.note = "Goes on from";
				step.note_link = { text: `#${held.pr.number}`, url: link };
			} else step.link = { text: `#${held.pr.number}`, url: link };
		}

		if (name === "Merge" || name === "Merged") {
			if (!isTyped(kind) && link !== undefined && held.pr !== undefined) step.link = { text: `#${held.pr.number}`, url: link };

			if (name === "Merge" && last.mark !== "done") {
				const unreviewed = held.reviewSkip === "approval" || held.reviewSkip === "plain";

				step.note = [mergeNote(held), ...(unreviewed ? [ENDS_UNREVIEWED] : [])].filter((line) => line !== undefined).join("\n") || undefined;

				if (held.reviewSkip === "approval" && held.ghApproved !== true) step.at = { kind: "you" };
			}
		}

		if (last.mark === "now-yours" && question !== undefined && (stepOf(kind, state ?? "") === undefined || isTyped(kind))) step.note = question;

		const skip = held.skips?.[last.state];
		const where = { kind, state: held.state, visits: held.visits };

		if (last.mark === "skipped" && skip !== undefined) {
			step.note = skip.why;
			step.at = { kind: "label", text: skip.by === "hum" ? "Skipped by Hum" : "Skipped by you" };

			if (skip.by === "you" && !done && !passed(where, last.state)) step.button = { label: "Put it back", action: { name: "hum.put-back", args: { todo, step: last.state } }, after: "note" };
		} else if (last.mark === "next" && skipAsk?.step !== last.state && skippableNow(where, last.state)) step.button = { label: "Skip", action: { name: "hum.skip", args: { todo, step: last.state } } };

		const rule = kind.machine.states[last.state]?.meta?.rule;

		if (last.mark === "next" && rule !== undefined) step.mark = "optional";

		if (last.mark === "next" && step.at === undefined && doneBy(kind, group.map((raw) => raw.state), name).kind === "you") step.at = { kind: "you" };

		if (last.mark === "next" && rule !== undefined) step.note = [step.note, `Skipped when ${rule}`].filter((line) => line !== undefined).join("\n");

		if (step.at === undefined && last.mark !== "done" && last.mark !== "skipped" && last.mark !== "next" && last.mark !== "optional") {
			const label = name === "Review" ? "Reviewer" : name === "Checks" || name === "Merge" ? "GitHub" : undefined;

			if (label !== undefined) step.at = { kind: "label", text: label };
		}

		if (skipAsk?.step === last.state && last.mark === "next") {
			const ids = askIds(todo);

			step.id = last.state;
			step.children = [...(skipAsk.warning === undefined ? [] : [ids.warning]), ids.why, ids.bar];
			step.show = "open";
			step.open = true;
		}

		steps.push(step);
	}

	return steps;
};

export type Facts = {
	readonly todo: number;
	readonly turn: "stuck" | "you" | "agent" | "hum" | undefined;
	readonly step: string | undefined;
	readonly since: number | undefined;
	readonly ended: boolean;
	readonly late?: boolean | undefined;
};

export const factsOf = ({ todo, turn, step, since, ended, late }: Facts): FactLine[] => {
	const rows: FactLine[] = [];

	if (!ended && turn !== undefined) {
		const who = turn === "you" || turn === "stuck" ? "You" : turn === "hum" ? "hum" : `#${todo} ${step ?? "Talk"}`;
		const value = late === true ? `${who} · late` : who;

		const held: FactLine = { label: "Holds it", value, tone: turn === "stuck" ? "red" : turn === "you" ? "amber" : null };

		if (since !== undefined) held.age = since;

		rows.push(held);
	}

	return rows;
};
