import type { Wait } from "./panel.ts";
import type { CapEntry } from "./run-cap.ts";
import type { Kind, Level } from "./schema.ts";

export type ReproFiles = { readonly commit: string; readonly files: Readonly<Record<string, string>> };

export type Proof = ReproFiles & { readonly check: string };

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
	last?: string;
	agents?: Record<string, string>;
	approved?: string;
	waiting?: string;
	held?: "stuck" | "cap";
	unreported?: readonly string[];
	check?: string;
	proof?: Proof;
	visits?: Record<string, number>;
	taken?: [string, string][];
	entered?: string;
	readonly log: CapEntry[];
	readonly fixRuns: number[];
	failure?: string | undefined;
	conflict?: string | undefined;
	unlanded?: readonly string[] | undefined;
	why?: string;
};

export type Saved = {
	readonly run?: Omit<Run, "kind"> & { readonly kind: string };
	readonly ask?: Pick<Wait, "text" | "choices" | "cap">;
	readonly ci?: { readonly step: string; readonly branch: string };
	readonly kindAsked?: true;
	readonly landed?: true | undefined;
	readonly stopped?: true | undefined;
};
