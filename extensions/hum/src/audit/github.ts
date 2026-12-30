import * as z from "zod";
import type { Gh } from "../intake.ts";
import { names } from "../issue-end.ts";
import type { Github, Pr } from "./types.ts";

const PAGE = 100;

type Chunk = { readonly prs: readonly number[]; readonly issues: readonly number[] };

const Run = z.object({ name: z.string().nullish(), conclusion: z.string().nullish() });

const Source = z.object({
	number: z.number(),
	title: z.string().nullish(),
	createdAt: z.string(),
	mergedAt: z.string().nullable(),
	body: z.string(),
	files: z.object({ nodes: z.array(z.object({ path: z.string() })) }),
	reviews: z.object({ totalCount: z.number() }),
	latestOpinionatedReviews: z.object({ nodes: z.array(z.object({ state: z.string() })) }),
	commits: z.object({ nodes: z.array(z.object({ commit: z.object({ statusCheckRollup: z.object({ contexts: z.object({ nodes: z.array(Run) }) }).nullable() }) })) }),
});

const Answer = z.object({
	data: z.object({
		repository: z.record(
			z.string(),
			z.union([
				z.null(),
				Source,
				z.object({ timelineItems: z.object({ nodes: z.array(z.object({ source: Source.partial().nullish() })) }) }),
			]),
		),
	}),
});

const FIELDS = `number title createdAt mergedAt body files(first: 100) { nodes { path } } reviews(first: 1, states: CHANGES_REQUESTED) { totalCount } latestOpinionatedReviews(first: 20) { nodes { state } } commits(last: 1) { nodes { commit { statusCheckRollup { contexts(first: 100) { nodes { ... on CheckRun { name conclusion } } } } } } }`;

const queryOf = (prs: readonly number[], issues: readonly number[]): string =>
	`query($owner: String!, $name: String!) { repository(owner: $owner, name: $name) { ${prs.map((number) => `p${number}: pullRequest(number: ${number}) { ${FIELDS} }`).join(" ")} ${issues
		.map((number) => `i${number}: issue(number: ${number}) { timelineItems(first: 100, itemTypes: [CROSS_REFERENCED_EVENT]) { nodes { ... on CrossReferencedEvent { source { ... on PullRequest { ${FIELDS} } } } } } }`)
		.join(" ")} } }`;

const call = async (gh: Gh, query: string): Promise<string> => {
	try {
		return await gh(["api", "graphql", "-F", "owner={owner}", "-F", "name={repo}", "-f", `query=${query}`]);
	} catch (error) {
		const printed = z.object({ stdout: z.string().trim().min(1) }).safeParse(error);

		if (printed.success) return printed.data.stdout;

		throw error;
	}
};

const ROOT = ".";

const prOf = (source: z.infer<typeof Source>, reviewCheck: string): Pr => {
	const checks = source.commits.nodes.flatMap((one) => one.commit.statusCheckRollup?.contexts.nodes ?? []);
	const approved = source.latestOpinionatedReviews.nodes.some((review) => review.state === "APPROVED") || checks.some((check) => check.name === reviewCheck && check.conclusion === "SUCCESS");
	const folders = new Set(source.files.nodes.map((file) => (file.path.includes("/") ? (file.path.split("/")[0] ?? ROOT) : ROOT)));

	return { number: source.number, title: source.title?.trim() || undefined, createdAt: Date.parse(source.createdAt), mergedAt: source.mergedAt === null ? undefined : Date.parse(source.mergedAt), approved, sentBack: source.reviews.totalCount, folders: [...folders] };
};

const chunks = <T>(all: readonly T[]): T[][] => Array.from({ length: Math.ceil(all.length / PAGE) }, (_, i) => all.slice(i * PAGE, (i + 1) * PAGE));

export const readGithub = async (gh: Gh, reviewCheck: string, prNumbers: readonly number[], issueNumbers: readonly number[]): Promise<Github> => {
	const prs = new Map<number, Pr>();
	const issues = new Map<number, readonly number[]>();

	const asks: Chunk[] = [...chunks(prNumbers).map((prs) => ({ prs, issues: [] })), ...chunks(issueNumbers).map((issues) => ({ prs: [], issues }))];

	for (const ask of asks) {
		const { repository } = Answer.parse(JSON.parse(await call(gh, queryOf(ask.prs, ask.issues)))).data;

		for (const number of ask.prs) {
			const found = repository[`p${number}`];

			if (found !== null && found !== undefined && "number" in found) prs.set(number, prOf(found, reviewCheck));
		}

		for (const number of ask.issues) {
			const found = repository[`i${number}`];
			const named: number[] = [];

			if (found !== null && found !== undefined && "timelineItems" in found) {
				for (const { source } of found.timelineItems.nodes) {
					const full = Source.safeParse(source);

					if (!full.success || !names(full.data.body, number)) continue;

					prs.set(full.data.number, prOf(full.data, reviewCheck));
					named.push(full.data.number);
				}
			}

			issues.set(number, named);
		}
	}

	return { prs, issues };
};
