import type { HistoryAsk } from "../../../../packages/contracts/generated/history/HistoryAsk";
import type { Step, Type } from "../type.ts";
import type { Github, Pr, Row } from "./types.ts";

export type Base = "change" | "draft" | "find";

export type Facts = {
	readonly ask: HistoryAsk;
	readonly prs: readonly Pr[];
	readonly asked: number;
	readonly folder: string | undefined;
	readonly looked: boolean;
	readonly byGithub: boolean;
};

export const NAMES = { change: "Change", draft: "Draft first", find: "Find out" } as const satisfies Record<Base, string>;

const HALF = 2;

const TENTH = 10;

const share = (count: number, of: number): "step" | "optional" | undefined => (of === 0 ? undefined : count * HALF >= of ? "step" : count * TENTH >= of ? "optional" : undefined);

const numbers = (ask: HistoryAsk, kind: "issue" | "pr"): number[] => ask.marks.flatMap((mark) => (mark.kind === kind && mark.number !== undefined && mark.number !== null ? [mark.number] : []));

export const factsOf = ({ ask }: Row, github: Github | undefined): Facts => {
	const own = numbers(ask, "pr");
	const viaIssue = numbers(ask, "issue").flatMap((issue) => github?.issues.get(issue) ?? []);
	const all = [...new Set([...own, ...viaIssue])];
	const prs = all.flatMap((number) => github?.prs.get(number) ?? []).sort((a, b) => a.createdAt - b.createdAt);
	const [first, next] = prs;
	const single = first !== undefined && first.folders.length === 1 && next !== undefined && first.mergedAt !== undefined && first.mergedAt < next.createdAt;
	const looked = ask.marks.some((mark) => mark.kind === "reply" && prs.some((pr) => mark.at >= pr.createdAt && (pr.mergedAt === undefined || mark.at <= pr.mergedAt)));

	return { ask, prs, asked: all.length, folder: single ? first.folders[0] : undefined, looked, byGithub: own.length === 0 && viaIssue.length > 0 };
};

const FAILS = new Map([["checks", "build"], ["review", "build"], ["look-app", "build"], ["merge", "build"], ["pick", "draft"], ["read", "look"]]);

const make = (id: string, name: string, who: Step["who"], extra: Partial<Step> = {}): Step => {
	const step: Step = { id, name, does: name, who, ...extra };

	if (who === "Agent" && step.prompt === undefined) step.prompt = `${name}.`;

	return id === "ask" ? step : { fails: FAILS.get(id) ?? "you", ...step };
};

export const RULES = { issue: "nobody asked for one", folder: "the Issue already has them", look: "nobody asked to look at it", pad: "the answer is short" } as const;

export const draftSkill = (ask: HistoryAsk, mark: HistoryAsk["marks"][number]): boolean => {
	const drafted = ask.marks.find((one) => one.kind === "draft");

	return drafted !== undefined && mark.at <= drafted.at;
};

const timesOf = (all: readonly Facts[]) => {
	const times = new Map<string, number[]>();
	const put = (id: string, ms: number): void => void times.set(id, [...(times.get(id) ?? []), ms]);

	for (const facts of all) {
		let since = facts.ask.start;

		for (const mark of facts.ask.marks) {
			const id = mark.kind === "issue" ? "issue" : mark.kind === "draft" ? "draft" : mark.kind === "pad" ? "pad" : mark.kind === "reply" && facts.looked ? "look-app" : undefined;

			if (id !== undefined) put(id, Math.max(0, mark.at - since));

			since = mark.at;
		}

		const merged = facts.prs.find((pr) => pr.mergedAt !== undefined);

		if (merged?.mergedAt !== undefined) put("merge", Math.max(0, merged.mergedAt - merged.createdAt));
	}

	return Object.fromEntries(times);
};

export type Counted = { readonly type: Type; readonly times: Readonly<Record<string, readonly number[]>> };

export const stepsOf = (base: Base, name: string, all: readonly Facts[], github: boolean, skill?: string): Counted => {
	const n = all.length;
	const count = (pick: (facts: Facts) => boolean): number => all.filter(pick).length;
	const has = (kind: HistoryAsk["marks"][number]["kind"]) => (facts: Facts) => facts.ask.marks.some((mark) => mark.kind === kind);
	const issues = count(has("issue"));
	const folders = new Map<string, number>();

	for (const facts of all) if (facts.folder !== undefined) folders.set(facts.folder, (folders.get(facts.folder) ?? 0) + 1);

	const [folder, folderAsks] = [...folders.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))[0] ?? [undefined, 0];
	const built = count((facts) => facts.byGithub);
	const looks = count((facts) => facts.looked);
	const sent = all.reduce((sum, facts) => sum + facts.prs.filter((pr) => pr.sentBack > 0).length, 0);
	const prs = all.reduce((sum, facts) => sum + facts.prs.length, 0);
	const out: Step[] = [make("ask", "Ask", "You")];
	const optional = (kind: "step" | "optional" | undefined, rule: string, always = false) => (kind === "optional" || (kind === "step" && always) ? { optional: rule } : {});
	const where = (what: string, of: number, how: number) => ({ source: `${how} of ${of} asks: ${what}` });
	const skillStep = skill === undefined ? [] : [make(`skill-${skill}`, `Use ${skill}`, "Agent", { prompt: `Use the ${skill} skill.`, does: `Uses the ${skill} skill`, source: `${n} of ${n} asks named ${skill}` })];

	if (base === "find") {
		const pad = share(count(has("pad")), n);

		out.push(make("look", "Look into it", "Agent"), ...skillStep);

		if (pad !== undefined) out.push(make("pad", "Write a Pad", "Agent", { ...optional(pad, RULES.pad), ...where("a Pad written", n, count(has("pad"))) }));

		out.push(make("read", "Read it", "You"));
	} else {
		const issue = share(issues, n);

		if (base === "draft") out.push(make("draft", "Draft", "Agent", where("a draft written", n, count(has("draft")))), make("pick", "Pick", "You"));

		if (issue !== undefined) out.push(make("issue", "Issue", "Agent", { ...optional(issue, RULES.issue, base === "change"), ...where("an Issue filed", n, issues) }));

		const folderShare = github && folder !== undefined ? share(folderAsks, n) : undefined;

		if (folder !== undefined && folderShare !== undefined) out.push(make("folder", `${folder} PR`, "Agent", { ...optional(folderShare, RULES.folder), ...where(`a first PR in ${folder} only, merged before the next opened`, n, folderAsks) }));

		out.push(...skillStep);

		const byGithub = issues > 0 && built * HALF >= issues;

		out.push(byGithub ? make("build", "Build and open a PR", "GitHub") : make("build", "Build and open a PR", "Agent"), make("checks", "Checks", "GitHub"));
		out.push(make("review", "Review", "hum", github && prs > 0 ? { source: `${sent} of ${prs} PRs were sent back by a review` } : {}));

		const look = github ? share(looks, n) : undefined;

		if (look !== undefined) out.push(make("look-app", "Look at it in the App", "You", { ...optional(look, RULES.look), ...where("an answer while the PR was open", n, looks) }));

		out.push(make("merge", "Merge", "hum"));
	}

	return { type: { name, end: base === "find" ? "answer" : "merged", steps: out }, times: timesOf(all) };
};
