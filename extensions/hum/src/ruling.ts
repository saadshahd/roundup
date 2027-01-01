import type { Host } from "./host.ts";
import { nextStep } from "./machine.ts";
import type { Run } from "./saved.ts";
import { reads } from "./steps.ts";
import { mark, NO_REASON, putBack, reviewState, skippableNow, started, type ReviewSkip, type SkipAsk } from "./skip.ts";

const REVIEW_WARNING = "The Todo will end as “Merged, not reviewed”, never as landed.";

const approvalWarning = (base: string): string => `GitHub asks for a review on ${base === "" ? "main" : base}, so the merge comes to you.`;

const CHECK_WARNING = "GitHub still reviews this PR. Only Hum's own review is skipped.";

const QUESTION = "Does this rule hold for this Todo? Answer from its text and the last note.";

const CHOICES = { yes: "Yes", no: "No" } as const;

const MAX_RULE_HOPS = 8;

const capital = (text: string): string => `${text.charAt(0).toUpperCase()}${text.slice(1)}`;

const warningOf = async (host: Host, run: Run, reviewCheck: string): Promise<{ readonly text: string; readonly how: ReviewSkip }> => {
	const base = (await host.base?.()) ?? "";

	if (((await host.requiredChecks?.(base)) ?? []).includes(reviewCheck)) return { text: CHECK_WARNING, how: "check" };

	return (await host.needsApproval?.(base)) === true ? { text: `${REVIEW_WARNING} ${approvalWarning(base)}`, how: "approval" } : { text: REVIEW_WARNING, how: "plain" };
};

const afterOf = (run: Run, state: string): string | undefined => {
	const node = run.kind.machine.states[state];

	return node?.invoke !== undefined ? nextStep(run.kind, state, "done", reads(run)) : nextStep(run.kind, state, "go-on", reads(run));
};

const ruled = async (host: Host, id: number, run: Run, to: string): Promise<{ readonly next: string | undefined } | undefined> => {
	const rule = run.kind.machine.states[to]?.meta?.rule;

	if (rule === undefined || host.choose === undefined || started(run, to) || run.skipped?.includes(to) === true) return undefined;

	try {
		const todo = await host.todo(id);
		const note = [...(run.handed ?? [])].reverse().find((one) => one.note !== undefined)?.note ?? "";
		const answer = await host.choose({ question: `${QUESTION} Rule: ${rule}`, choices: Object.values(CHOICES), items: [{ text: `# ${todo.title}\n${todo.body}\nLast note: ${note}` }] });

		if (answer.status !== "answered" || answer.answers[0]?.choice !== CHOICES.yes) return undefined;
	} catch {
		return undefined;
	}

	mark(run, to, { by: "hum", why: capital(rule) });

	return { next: afterOf(run, to) };
};

export const arrivedAt = async (host: Host, id: number, run: Run, arrived: string | undefined): Promise<string | undefined> => {
	let to = arrived;

	for (let hops = 0; to !== undefined && hops < MAX_RULE_HOPS; hops += 1) {
		const skipped = await ruled(host, id, run, to);

		if (skipped === undefined) break;

		to = skipped.next;
	}

	return to;
};

type Seat = {
	readonly host: Host;
	readonly reviewCheck: string;
	readonly get: (id: number) => Run | undefined;
	readonly persist: (id: number) => Promise<void>;
	readonly redraw: () => Promise<void>;
	readonly stillOpen: (id: number, run: Run, text: string) => Promise<void>;
	readonly arm: (id: number, run: Run) => Promise<void>;
	readonly merged: (id: number, run: Run, number: number, head: string) => Promise<void>;
};

export const createSkipping = (seat: Seat) => {
	const asking = new Map<number, SkipAsk>();

	return {
		asking,

		mergedByUser: async (id: number, run: Run): Promise<void> => {
			const pr = run.pr;

			if (pr === undefined) return;

			if ((await seat.host.prState?.(pr.number)) === "merged") return seat.merged(id, run, pr.number, pr.head ?? "");

			return seat.stillOpen(id, run, `PR #${pr.number} is still open. Merge it on GitHub, then say so.`);
		},

		approved: async (id: number, run: Run, over: boolean): Promise<void> => {
			run.ghApproved = true;

			if (run.reviewSkip === "approval" && !over) await seat.arm(id, run);
		},

		skipAsk: async (id: number, step: string): Promise<void> => {
			const run = seat.get(id);

			if (run !== undefined && skippableNow(run, step)) asking.set(id, { step, warning: step === reviewState(run.kind) ? (await warningOf(seat.host, run, seat.reviewCheck)).text : undefined });
			else asking.delete(id);

			await seat.redraw();
		},

		skipDo: async (id: number, step: string, why: string): Promise<void> => {
			const run = seat.get(id);

			asking.delete(id);

			if (run !== undefined && skippableNow(run, step)) {
				mark(run, step, { by: "you", why: why.trim() === "" ? NO_REASON : why.trim() });

				if (step === reviewState(run.kind)) run.reviewSkip = (await warningOf(seat.host, run, seat.reviewCheck)).how;

				await seat.persist(id);
			}

			await seat.redraw();
		},

		skipCancel: async (id: number): Promise<void> => {
			asking.delete(id);
			await seat.redraw();
		},

		putBack: async (id: number, step: string): Promise<void> => {
			const run = seat.get(id);

			if (run !== undefined && putBack(run, step)) await seat.persist(id);

			await seat.redraw();
		},
	};
};

