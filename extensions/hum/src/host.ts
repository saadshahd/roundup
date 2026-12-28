import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import type { Seen } from "./issue-end.ts";
import type { CheckRan } from "./checks.ts";
import type { Change } from "./decide/risk.ts";
import type { ReproFiles, Saved, Tally } from "./saved.ts";

export type TodoText = { readonly id: number; readonly title: string; readonly body: string; readonly refs: readonly string[]; readonly blocked?: boolean; readonly blockers?: readonly number[] };

export type StepSpawn = {
	readonly prompt: string;
	readonly name: string;
	readonly todo: number;
	readonly worktree: { readonly branch: string };
	readonly group?: { readonly key: string; readonly name: string };
	model?: string;
	engine?: string;
};

export type Host = {
	readonly todo: (id: number) => Promise<TodoText>;
	readonly pad: (ref: string) => Promise<string>;
	readonly comments: (id: number) => Promise<readonly { readonly author: string; readonly body: string }[]>;
	readonly settings: () => Promise<{ readonly todosAtOnce: number; readonly runCap: number; readonly runsOn?: string; readonly defaultKind?: string; readonly githubIntake?: boolean }>;
	readonly spawn: (params: StepSpawn) => Promise<{ readonly id: string }>;
	readonly ask: (params: { readonly id: number; readonly text: string; readonly choices: readonly string[] }) => Promise<void>;
	readonly complete: (id: number) => Promise<void>;
	readonly handToUser: (id: number) => Promise<void>;
	readonly takeBack?: (id: number) => Promise<void>;
	readonly send: (agent: string, body: string) => Promise<void>;
	readonly comment?: (id: number, body: string) => Promise<void>;
	readonly show?: (panel: Panel) => Promise<void>;
	readonly stop?: (agent: string) => Promise<void>;
	readonly worktree?: (branch: string) => Promise<void>;
	readonly hideAll?: (group: string) => Promise<void>;
	readonly gone?: (ids: readonly number[]) => Promise<readonly number[]>;
	readonly has: (agent: string) => Promise<boolean>;
	readonly ended?: (agent: string) => Promise<string | undefined>;
	readonly startCi?: (params: CiStart) => Promise<{ readonly refused: boolean }>;
	readonly agents?: () => Promise<readonly string[]>;
	readonly started?: (group: string, name: string) => Promise<string | undefined>;
	readonly checkCommand?: () => Promise<string | undefined>;
	readonly runCheck?: (params: { readonly command: string; readonly branch: string; readonly onBase: boolean; readonly at?: string | undefined }) => Promise<CheckRan>;
	readonly changes?: (branch: string) => Promise<Change>;
	readonly repro?: (branch: string) => Promise<ReproFiles>;
	readonly blobs?: (branch: string, paths: readonly string[]) => Promise<Readonly<Record<string, string>>>;
	readonly openPr: (change: ReadyChange) => Promise<{ readonly number: number; readonly missingLabels?: readonly string[] }>;
	readonly armAutoMerge: (number: number) => Promise<void>;
	readonly parts?: {
		readonly create: (part: { readonly title: string; readonly body: string; readonly blockers: readonly number[] }) => Promise<number>;
		readonly own: (id: number) => Promise<void>;
		readonly block: (id: number, blockers: readonly number[]) => Promise<void>;
		readonly list: () => Promise<ReadonlyMap<number, { readonly done: boolean; readonly mine: boolean }>>;
	};
	readonly commit?: (branch: string, message: string) => Promise<void>;
	readonly land?: (agent: string) => Promise<{ readonly merged: true } | { readonly refused: string }>;
	readonly base?: () => Promise<string>;
	readonly requiresPr?: (base: string) => Promise<boolean>;
	readonly requiredChecks?: (base: string) => Promise<readonly string[]>;
	readonly draftPath?: (branch: string) => Promise<string | undefined>;
	readonly draftExists?: (path: string) => Promise<boolean>;
	readonly syncBase?: (base: string) => Promise<void>;
	readonly pushBase?: (base: string) => Promise<void>;
	readonly unlanded?: (branch: string) => Promise<readonly string[]>;
	readonly head?: (branch: string) => Promise<string | undefined>;
	readonly bring?: (branch: string, base: string) => Promise<{ readonly conflicts: readonly string[] }>;
	readonly unreviewed?: () => Promise<readonly number[]>;
	readonly publish?: (branch: string, as: string) => Promise<void>;
	readonly push?: (branch: string) => Promise<void>;
	readonly linkPr?: (id: number, number: number, closes?: boolean) => Promise<void>;
	readonly patchId?: (branch: string) => Promise<string | undefined>;
	readonly order?: () => Promise<readonly number[]>;
	readonly owned?: () => Promise<readonly number[]>;
	readonly landed?: () => Promise<readonly number[]>;
	readonly asking?: () => Promise<readonly number[]>;
	readonly stopped?: () => Promise<readonly number[]>;
	readonly tally?: { readonly read: () => Promise<Tally>; readonly write: (tally: Tally) => Promise<void> };
	readonly prLink?: (number: number) => Promise<string | undefined>;
	readonly issues?: (numbers: readonly number[]) => Promise<ReadonlyMap<number, Seen>>;
	readonly issueFiled?: (todo: number) => Promise<number | undefined>;
	readonly load?: (id: number) => Promise<Saved | undefined>;
	readonly save?: (id: number, record: Saved | undefined) => Promise<void>;
};

export type CiStart = { readonly todo: number; readonly step: string; readonly branch: string; readonly answer?: string };

export type ReadyChange = { readonly branch: string; readonly base: string; readonly title: string; readonly body: string; readonly todo?: number };
