import type { Choose } from "../../../packages/contracts/generated/choose/Choose";
import type { ChooseParams } from "../../../packages/contracts/generated/choose/ChooseParams";
import type { HistoryAsk } from "../../../packages/contracts/generated/history/HistoryAsk";
import type { HistoryMark } from "../../../packages/contracts/generated/history/HistoryMark";
import { audit } from "../src/audit/index.ts";
import type { Reads } from "../src/audit/read.ts";
import type { Audit } from "../src/audit/types.ts";
import { checkType } from "../src/type.ts";

export type Group = {
	readonly n: number;
	readonly kind: "change" | "draft" | "find" | "idle";
	readonly reply?: boolean;
	readonly byGithub?: boolean;
	readonly skill?: string;
	readonly draftSkill?: boolean;
	readonly bare?: boolean;
};

const GAP = 100_000;

const iso = (ms: number): string => new Date(ms).toISOString();

const mark = (kind: HistoryMark["kind"], at: number, extra: Partial<HistoryMark> = {}): HistoryMark => ({ kind, at, ...extra });

const prJson = (number: number, start: number, body: string) => ({
	number,
	createdAt: iso(start + 2000),
	mergedAt: iso(start + 9000),
	body,
	files: { nodes: [{ path: "src/a.ts" }] },
	reviews: { totalCount: 0 },
	latestOpinionatedReviews: { nodes: [{ state: "APPROVED" }] },
	commits: { nodes: [] },
});

type Node = ReturnType<typeof prJson> | { readonly timelineItems: { readonly nodes: readonly { readonly source: object }[] } } | null;

export type Made = { readonly asks: HistoryAsk[]; readonly sorts: Map<string, string>; readonly prs: Map<number, ReturnType<typeof prJson>>; readonly issues: Map<number, number[]> };

export const made = (groups: readonly Group[]): Made => {
	const asks: HistoryAsk[] = [];
	const sorts = new Map<string, string>();
	const prs: Made["prs"] = new Map();
	const issues: Made["issues"] = new Map();
	let next = 1000;

	for (const group of groups) {
		for (let i = 0; i < group.n; i++) {
			const start = 10_000_000_000 - asks.length * GAP;
			const id = `a${asks.length}`;
			const marks: HistoryMark[] = [];

			if (group.skill !== undefined) marks.push(mark("skill", start + (group.draftSkill === true ? 100 : 700), { name: group.skill }));

			if (group.kind === "draft") marks.push(mark("draft", start + 500));

			if ((group.kind === "change" || group.kind === "draft") && group.bare !== true) {
				const issue = next++;
				const pr = next++;

				marks.push(mark("issue", start + 1000, { number: issue }));

				if (group.reply !== false && group.kind === "draft") marks.push(mark("reply", start + 3000));

				if (group.byGithub === true) {
					prs.set(pr, prJson(pr, start, `Closes #${issue}`));
					issues.set(issue, [pr]);
				} else {
					marks.push(mark("pr", start + 2000, { number: pr }));
					prs.set(pr, prJson(pr, start, "x"));
					issues.set(issue, []);
				}
			}

			if (group.kind === "find") sorts.set(id, "Find out");

			if (group.kind === "idle") sorts.set(id, "Change");

			asks.push({ id, engine: "claude-code", start, end: start + 9000, title: "", from: "user", marks });
		}
	}

	return { asks, sorts, prs, issues };
};

export type Stand = { readonly reads: Reads; readonly choices: ChooseParams[]; readonly ghCalls: string[]; readonly pages: number[]; readonly waits: { n: number } };

export const stand = (history: Made, over: { choose?: (params: ChooseParams) => Promise<Choose>; github?: "off" | "down" | "missing" } = {}): Stand => {
	const choices: ChooseParams[] = [];
	const ghCalls: string[] = [];
	const pages: number[] = [];
	const waits = { n: 0 };

	const choose = async (params: ChooseParams): Promise<Choose> => {
		choices.push(params);

		return { status: "answered", calls: 1, answers: params.items.map((item) => ({ choice: history.sorts.get(item.ask ?? "") ?? null })) };
	};

	const gh = async (args: readonly string[]): Promise<string> => {
		const query = String(args[args.length - 1]);

		ghCalls.push(query);

		if (over.github === "down") throw new Error("gh: not signed in");

		const repository = new Map<string, Node>();

		for (const [, key, number] of query.matchAll(/\b([pi])(\d+): /g)) {
			const n = Number(number);

			if (key === "p") repository.set(`p${n}`, over.github === "missing" ? null : (history.prs.get(n) ?? null));
			else repository.set(`i${n}`, { timelineItems: { nodes: (history.issues.get(n) ?? []).map((pr) => ({ source: { ...history.prs.get(pr), body: `Closes #${n}` } })) } });
		}

		return JSON.stringify({ data: { repository: Object.fromEntries(repository) } });
	};

	const reads: Reads = {
		asks: async ({ before, limit }) => {
			pages.push(limit);

			return { asks: history.asks.filter((ask) => before === undefined || ask.start < before).slice(0, limit), engines: [] };
		},
		choose: over.choose ?? choose,
		gh: over.github === "off" ? undefined : gh,
		reviewCheck: "review",
		giveWay: async () => void (waits.n += 1),
	};

	return { reads, choices, ghCalls, pages, waits };
};

export const run = (history: Made, over: Parameters<typeof stand>[1] = {}): Promise<Audit> => audit(stand(history, over).reads);

export const line = (result: Audit): string =>
	result.types.map((found) => `${found.type.name}: ${found.type.steps.map((step) => step.name + (step.optional === undefined ? "" : "?")).join(", ")}`).join(" | ");

export const refused = (result: Audit) => result.types.map((found) => checkType(found.type));
