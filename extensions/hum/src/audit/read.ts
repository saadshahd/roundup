import { scheduler } from "node:timers/promises";
import type { ChooseAnswer } from "../../../../packages/contracts/generated/choose/ChooseAnswer";
import type { ChooseParams } from "../../../../packages/contracts/generated/choose/ChooseParams";
import type { Choose } from "../../../../packages/contracts/generated/choose/Choose";
import type { HistoryAsk } from "../../../../packages/contracts/generated/history/HistoryAsk";
import type { HistoryRead } from "../../../../packages/contracts/generated/history/HistoryRead";
import type { Gh } from "../intake.ts";
import { readGithub } from "./github.ts";
import type { Github, Place, Row } from "./types.ts";

export type Reads = {
	readonly asks: (params: { readonly before?: number; readonly limit: number }) => Promise<HistoryRead>;
	readonly choose: (params: ChooseParams) => Promise<Choose>;
	readonly gh: Gh | undefined;
	readonly reviewCheck: string;
	readonly giveWay: () => Promise<void>;
	readonly progress?: (seen: Progress) => void;
	readonly halted?: () => boolean;
};

export type Progress = { readonly done: number; readonly total: number; readonly prs: number; readonly issues: number };

export type Read = { readonly rows: readonly Row[]; readonly github: Github | undefined; readonly engines: HistoryRead["engines"] };

const ASKS = 200;

const BATCH = 20;

const MAX_CALLS = 15;

const CHOICES = { change: "Change", draft: "Draft first", find: "Find out", none: "Only steers other work" } as const;

const QUESTION = "What is this ask done by: a change that is merged, a change that is merged which the user first wants to see as a draft, an answer, or does it only steer other work?";

const placeOf = (choice: ChooseAnswer["choice"]): Place => (choice === CHOICES.change ? "change" : choice === CHOICES.draft ? "draft" : choice === CHOICES.find ? "find" : "none");

const byCode = (ask: HistoryAsk): Place | undefined => {
	if (ask.marks.some((mark) => mark.kind === "draft")) return "draft";

	return ask.marks.some((mark) => mark.kind === "issue" || mark.kind === "pr") ? "change" : undefined;
};

const numbersOf = (rows: readonly Row[], kind: "issue" | "pr"): number[] => [...new Set(rows.flatMap((row) => row.ask.marks.flatMap((mark) => (mark.kind === kind && mark.number !== undefined && mark.number !== null ? [mark.number] : []))))];

export const giveWay = (): Promise<void> => scheduler.yield();

export const read = async (reads: Reads): Promise<Read> => {
	const rows: Row[] = [];
	const pending: number[] = [];
	let calls = 0;
	let lastSent = -1;
	let engineless = false;
	let exhausted = false;
	let before: number | undefined;
	let engines: HistoryRead["engines"] = [];

	const sort = async (): Promise<void> => {
		const at = pending.splice(0, BATCH);
		const answer = await reads.choose({ question: QUESTION, choices: Object.values(CHOICES), items: at.map((index) => ({ ask: rows[index]?.ask.id })) });

		lastSent = at[at.length - 1] ?? lastSent;
		calls += answer.calls;
		engineless = answer.status === "no-engine";

		if (answer.status !== "answered") return;

		for (const [k, index] of at.entries()) {
			const row = rows[index];
			const one = answer.answers[k];

			if (row !== undefined && one !== undefined) row.place = placeOf(one.choice);
		}
	};

	const room = (): boolean => !engineless && calls < MAX_CALLS;

	for (;;) {
		const page = await reads.asks(before === undefined ? { limit: ASKS } : { limit: ASKS, before });

		for (const ask of page.asks) {
			rows.push({ ask, place: byCode(ask) });

			if (rows[rows.length - 1]?.place === undefined && !engineless) pending.push(rows.length - 1);
		}

		before = page.asks[page.asks.length - 1]?.start;

		if (engines.length === 0) engines = page.engines;

		reads.progress?.({ done: rows.length, total: Math.max(rows.length, engines.reduce((sum, one) => sum + one.sessions, 0)), prs: numbersOf(rows, "pr").length, issues: numbersOf(rows, "issue").length });

		if (reads.halted?.() === true) return { rows, github: undefined, engines };

		while (room() && pending.length >= BATCH) await sort();

		if (page.asks.length === 0) {
			exhausted = true;
			break;
		}

		if (calls >= MAX_CALLS) break;

		await reads.giveWay();
	}

	while (room() && pending.length > 0) await sort();

	if (calls >= MAX_CALLS && (pending.length > 0 || !exhausted) && lastSent >= 0) rows.length = lastSent + 1;

	const issues = numbersOf(rows, "issue");
	const prs = numbersOf(rows, "pr");

	if (reads.gh === undefined) return { rows, github: undefined, engines };

	try {
		return { rows, github: await readGithub(reads.gh, reads.reviewCheck, prs, issues), engines };
	} catch {
		return { rows, github: undefined, engines };
	}
};
