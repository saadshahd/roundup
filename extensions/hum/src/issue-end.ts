import * as z from "zod";
import type { Gh } from "./intake.ts";

export const EVERY = 5;

export type ForPr = { readonly number: number; readonly state: "open" | "merged" | "closed"; readonly approved: boolean; readonly at: string };

export type Seen = { readonly closed: boolean; readonly notPlanned: boolean; readonly prs: readonly ForPr[] };

export type Verdict = { readonly prs: readonly number[]; readonly link: number | undefined; readonly end: "landed" | "unreviewed" | undefined; readonly user: string | undefined };

const Source = z.object({ number: z.number(), state: z.enum(["OPEN", "MERGED", "CLOSED"]), createdAt: z.string(), body: z.string(), reviewDecision: z.string().nullable() });

const Node = z.object({ source: Source.partial().nullable() });

const Answer = z.object({
	data: z.object({
		repository: z.record(
			z.string(),
			z.object({ state: z.enum(["OPEN", "CLOSED"]), stateReason: z.string().nullable(), timelineItems: z.object({ nodes: z.array(Node) }) }).nullable(),
		),
	}),
});

const alias = (issue: number): string => `i${issue}`;

const queryOf = (issues: readonly number[]): string =>
	`query($owner: String!, $name: String!) { repository(owner: $owner, name: $name) { ${issues
		.map((issue) => `${alias(issue)}: issue(number: ${issue}) { state stateReason timelineItems(first: 100, itemTypes: [CROSS_REFERENCED_EVENT]) { nodes { ... on CrossReferencedEvent { source { ... on PullRequest { number state createdAt body reviewDecision } } } } } }`)
		.join(" ")} } }`;

export const names = (body: string, issue: number): boolean => new RegExp(`\\b(?:closes|refs)\\s+#${issue}(?!\\d)`, "i").test(body);

const STATES = { OPEN: "open", MERGED: "merged", CLOSED: "closed" } as const;

export const askIssues = async (gh: Gh, issues: readonly number[]): Promise<ReadonlyMap<number, Seen>> => {
	const answer = Answer.parse(JSON.parse(await gh(["api", "graphql", "-F", "owner={owner}", "-F", "name={repo}", "-f", `query=${queryOf(issues)}`])));
	const seen = new Map<number, Seen>();

	for (const issue of issues) {
		const found = answer.data.repository[alias(issue)];

		if (found === undefined || found === null) continue;

		const prs = new Map<number, ForPr>();

		for (const { source } of found.timelineItems.nodes) {
			const { number, state, createdAt, body, reviewDecision } = source ?? {};

			if (number === undefined || state === undefined || createdAt === undefined || !names(body ?? "", issue)) continue;

			prs.set(number, { number, state: STATES[state], approved: reviewDecision === "APPROVED", at: createdAt });
		}

		seen.set(issue, { closed: found.state === "CLOSED", notPlanned: found.stateReason === "NOT_PLANNED", prs: [...prs.values()].sort((a, b) => a.at.localeCompare(b.at)) });
	}

	return seen;
};

export const judge = (seen: Seen): Verdict => {
	const prs = seen.prs.map(({ number }) => number);
	const link = seen.prs.findLast(({ state }) => state === "open")?.number;
	const none = { prs, link, end: undefined, user: undefined };

	if (!seen.closed || link !== undefined) return none;

	const merged = seen.prs.filter(({ state }) => state === "merged");

	if (seen.notPlanned) return { ...none, user: "GitHub closed the Issue as not planned." };

	if (merged.length === 0) return { ...none, user: "GitHub closed the Issue and no pull request for it merged." };

	return { ...none, end: merged.every(({ approved }) => approved) ? "landed" : "unreviewed" };
};

export const numberOf = (text: string | undefined): number | undefined => {
	const digits = /(\d+)\D*$/.exec(text ?? "")?.[1];

	return digits === undefined ? undefined : Number(digits);
};

export const filedMark = (todo: number): string => `hum-todo: ${todo}`;
