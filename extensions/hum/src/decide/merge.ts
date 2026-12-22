import picomatch from "picomatch";
import { proofFor } from "../checks.ts";
import type { HumConfig, Level, REVIEWS } from "../schema.ts";
import type { Placement } from "./risk.ts";

export type Unclear =
	| { readonly cause: "paths"; readonly paths: readonly string[] }
	| { readonly cause: "abstained"; readonly boundary: string; readonly why: string };

export type Route = {
	readonly level: Level;
	readonly unclear: readonly Unclear[];
	readonly mergesAlone: boolean;
	readonly proof: string | undefined;
};

export type Landing =
	| { readonly via: "push" }
	| { readonly via: "pull-request"; readonly autoMerge: boolean }
	| { readonly via: "wait" };

const STRICTEST_PROOF = "the owner's word that the change is proven";

export type Approvals = { readonly review: boolean; readonly owner: boolean };

const DONE_BY = ["checks", "review", "owner", "split"] as const;

export type DoneBy = (typeof DONE_BY)[number];

const REVIEW_APPROVAL = "approve";

export const doesApprove = (verdict: { readonly head: string; readonly event: string } | undefined, head: string): boolean => verdict?.head === head && verdict.event === REVIEW_APPROVAL;

const APPROVALS_OWNER_FIRST = ["owner", "review"] as const satisfies readonly (keyof Approvals & DoneBy)[];

const clearedBy = (approvals: Approvals): DoneBy => APPROVALS_OWNER_FIRST.find((approval) => approvals[approval]) ?? "checks";

export const reachesDoneBy = (approvals: Approvals, cleared: boolean): DoneBy => (cleared ? clearedBy(approvals) : "owner");

const CLEARED_BY = {
	none: () => true,
	agent: (approvals) => approvals.review,
	owner: () => false,
} as const satisfies Record<(typeof REVIEWS)[number], (approvals: Approvals) => boolean>;

const NO_APPROVALS: Approvals = { review: false, owner: false };

export const routeOf = (
	placement: Placement,
	paths: HumConfig["paths"],
	kind: string,
	touched: readonly string[],
	abstentions: readonly Unclear[] = [],
): Route => {
	const { level } = placement;
	const unclear: Unclear[] = [...(placement.unclear.length > 0 ? [{ cause: "paths", paths: placement.unclear } as const] : []), ...abstentions];

	const proofs = paths
		.filter(
			(rule) =>
				rule.level === level.name &&
				touched.some((path) => picomatch(rule.glob, { dot: true })(path)),
		)
		.flatMap((rule) => proofFor(rule, kind) ?? []);

	return {
		level,
		unclear,
		mergesAlone: isCleared({ level, unclear }, NO_APPROVALS),
		proof:
			level.release === "after-proof"
				? proofs.join("; ") || STRICTEST_PROOF
				: undefined,
	};
};

export const isCleared = (route: Pick<Route, "level" | "unclear">, approvals: Approvals): boolean =>
	approvals.owner || (route.unclear.length === 0 && CLEARED_BY[route.level.review](approvals));

export const landingOf = (
	{ requiresPullRequest, cleared }: { readonly requiresPullRequest: boolean; readonly cleared: boolean },
): Landing => {
	if (requiresPullRequest) return { via: "pull-request", autoMerge: cleared };

	return cleared ? { via: "push" } : { via: "wait" };
};
