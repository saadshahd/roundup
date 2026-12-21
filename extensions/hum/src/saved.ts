import type { Wait } from "./panel.ts";
import type { CapEntry } from "./run-cap.ts";
import type { Kind, Level } from "./schema.ts";

/** The repro's commit and the files it wrote, by path to content id (HU65). */
export type ReproFiles = { readonly commit: string; readonly files: Readonly<Record<string, string>> };

/** What a fix Todo's repro step reported (HU65): the command of its check, with the repro's commit and files. */
export type Proof = ReproFiles & { readonly check: string };

export type Run = {
	kind: Kind;
	/** HU67: the level the change was placed at once its checks passed, and the review that level takes. */
	level?: Level;
	review?: string;
	state: string;
	readonly branch?: string;
	/** Whether the run can talk with the owner: true on this Mac, false on the runner (`talks`). */
	readonly talks: boolean;
	agent?: string;
	clear?: boolean;
	skipped?: string[];
	/** The latest step Agent, whose Worktree Landing lands (HU66). */
	last?: string;
	agents?: Record<string, string>;
	/** The patch identity the owner approved at `owner-review` (HU66). */
	approved?: string;
	waiting?: string;
	/** What the open question on the Todo asks (HU63): the kind ended `stuck`, or the run cap held the step back. */
	held?: "stuck" | "cap";
	/** The events a step's Agent ended without reporting, which the user was asked to pick from. */
	unreported?: readonly string[];
	/** The check command a step's report gave, for later steps (HU65). */
	check?: string;
	proof?: Proof;
	/** HU117: how many times the run entered each state, `queued` included; a run saved before it has none. */
	visits?: Record<string, number>;
	/** HU117: the arrows `[from, to]` the run took, `queued` to the kind's initial state first. */
	taken?: [string, string][];
	/** HU117: the state the run entered last, which a step that ends stuck leaves apart from `state`. */
	entered?: string;
	readonly log: CapEntry[];
	/** The log lengths at which fix runs started (HU64). */
	readonly fixRuns: number[];
	/** The last of the failing check's output, for the fix run that follows (HU64). */
	failure?: string | undefined;
	/** HU134: what the last Landing said when the change no longer rebased on the base, until the owner picks what comes next. */
	conflict?: string | undefined;
	/** HU104: the files the step Worktree held uncommitted when the Todo completed. */
	unlanded?: readonly string[] | undefined;
	/** HU89: why the run is held `stuck`, in a few plain words. */
	why?: string;
};

/** HU70: a Todo's run as `$.store` keeps it; the kind is its name in the library. */
export type Saved = {
	readonly run?: Omit<Run, "kind"> & { readonly kind: string };
	/** The open question: its text, choices and, at the run cap, its count. */
	readonly ask?: Pick<Wait, "text" | "choices" | "cap">;
	readonly ci?: { readonly step: string; readonly branch: string };
	/** The Todo has no run yet, and the kind question is open. */
	readonly kindAsked?: true;
	readonly landed?: true | undefined;
};
