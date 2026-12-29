import type { Wait } from "./panel.ts";
import type { CapEntry } from "./run-cap.ts";
import type { ReviewSkip, Skip } from "./skip.ts";
import type { HumConfig as Config, Kind, Level } from "./schema.ts";

export type Picked = { readonly by: "you" | "hum" | "part"; readonly why: string };

export type Changed = { readonly from: string; readonly pr?: number | undefined; readonly drafted?: true | undefined; readonly made: readonly string[] };

export type PartRecord = { id: number; readonly title: string; readonly body: string; blockers: number[]; answer?: "without" };

export type ReproFiles = { readonly commit: string; readonly files: Readonly<Record<string, string>> };

export type Handed = { readonly step: string; readonly note?: string | undefined; readonly issue?: string | undefined; readonly file?: string | undefined };

export type Proof = ReproFiles & { readonly check: string };

export type Pending = { readonly event?: string; readonly said?: string; readonly retry?: string; readonly again?: "continue" | "fresh" | "step" };

export type Run = {
	kind: Kind;
	level?: Level;
	review?: string;
	state: string;
	readonly branch?: string;
	readonly talks: boolean;
	agent?: string;
	clear?: boolean;
	skipped?: string[];
	skips?: Record<string, Skip>;
	reviewSkip?: ReviewSkip | undefined;
	ghApproved?: true | undefined;
	last?: string;
	agents?: Record<string, string>;
	approved?: string;
	reviewedHead?: string | undefined;
	draft?: string | undefined;
	waitingChecks?: true | undefined;
	lateDone?: string[] | undefined;
	pr?: { number: number; foreign?: true | undefined; head?: string | undefined; acted?: string | undefined; again?: "fix" | "open" | undefined; armed?: true | undefined; standing?: "checks" | "review" | "merge" | undefined };
	merged?: true;
	stepPr?: { readonly number: number; readonly step: string; standing?: "checks" | "review" | "merge" | undefined } | undefined;
	stepPrs?: { readonly number: number; readonly approved: boolean }[] | undefined;
	issue?: { readonly number: number; prs?: readonly number[] | undefined; waiting?: true | undefined } | undefined;
	note?: string;
	waiting?: string;
	held?: "stuck" | "cap";
	unreported?: readonly string[];
	check?: string;
	handed?: Handed[];
	proof?: Proof;
	visits?: Record<string, number>;
	taken?: [string, string][];
	entered?: string;
	left?: Record<string, number>;
	since?: number;
	replies?: number[];
	waited?: Record<string, number>;
	askedAt?: number | undefined;
	endedAt?: number;
	readonly log: CapEntry[];
	readonly fixRuns: number[];
	failure?: string | undefined;
	conflict?: string | undefined;
	unlanded?: readonly string[] | undefined;
	why?: string;
	moving?: true | undefined;
	pending?: Pending | undefined;
	parts?: PartRecord[];
	partAsk?: number | undefined;
	splitAt?: string | undefined;
	own?: true | undefined;
	pick?: Picked | undefined;
	changed?: Changed | undefined;
	keeping?: true | undefined;
	version?: number | undefined;
};

export type Saved = {
	readonly run?: Omit<Run, "kind"> & { readonly kind: string };
	readonly ask?: Pick<Wait, "text" | "choices" | "cap">;
	readonly ci?: { readonly step: string; readonly branch: string };
	readonly kindAsked?: true;
	readonly landed?: true | undefined;
	readonly unreviewed?: true | undefined;
	readonly stopped?: true | undefined;
	readonly endedAt?: number | undefined;
	readonly counted?: { readonly kind: string; readonly landed: boolean } | undefined;
	readonly tally?: Tally | undefined;
};

export type Tally = Readonly<Record<string, { readonly ended: number; readonly landed: number; readonly steps?: Readonly<Record<string, readonly number[]>> | undefined; readonly total?: readonly number[] | undefined }>>;

export type Library = {
	readonly kinds: Readonly<Record<string, Kind>>;
	readonly versions?: Readonly<Record<string, Kind>> | undefined;
	readonly roles: Readonly<Record<string, string>>;
	readonly skills?: Readonly<Record<string, readonly string[]>>;
	readonly config?: Config;
};
