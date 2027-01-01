import isGitRefNameValid from "is-git-ref-name-valid";
import * as z from "zod";
import shippedConfig from "../defaults/hum.json" with { type: "json" };

const SCHEMA_VERSION = 3;

const TALK_PURPOSES = ["ideate", "design", "pick"] as const;

const PURPOSES = ["plan", "build", "fix", "review", ...TALK_PURPOSES] as const;

const SIZES = ["small", "medium", "large"] as const;

const TIERS = ["light", "standard", "top"] as const;

const EFFORTS = ["low", "medium", "high"] as const;

const name = z.string().min(1);

const SAMPLE_ITEM_ID = "0";

const isBranchPrefix = (prefix: string): boolean => isGitRefNameValid(`refs/heads/${prefix}${SAMPLE_ITEM_ID}`);

const branchPrefix = z
	.string()
	.endsWith("/", "a branch prefix ends with '/'")
	.refine(isBranchPrefix, "a branch prefix followed by an item id must make a valid git branch name");

const MERGE_METHODS = ["merge", "squash", "rebase"] as const;


export const REVIEWS = ["none", "agent", "owner"] as const;

const RELEASES = ["at-once", "after-proof"] as const;

const BREAKS = ["follow-up", "block"] as const;

const GRADED = ["impact", "verification", "rollback", "errorDetection", "alignment"] as const;

const isRegExp = (source: string): boolean => {
	try {
		return new RegExp(source).source.length > 0;
	} catch {
		return false;
	}
};

const pattern = z.string().min(1).refine(isRegExp, "a pattern is a valid regular expression");

const date = z.iso.date();

const isInsideRepo = (path: string): boolean => !path.startsWith("/") && !path.endsWith("/") && !path.split("/").includes("..");

const count = z.int().positive();

const fraction = z.number().gt(0).lt(1);

const Launch = z.union([
	z.strictObject({ glob: name, level: name, from: date, until: date }).refine(({ from, until }) => from < until, "a launch ends after it starts"),
	z.strictObject({ glob: name, level: name, base: name }),
]);

export type Launch = z.infer<typeof Launch>;

const Shipped = z.object({
	checks: z.array(name).describe("The shell commands that must all exit 0 in a run's clone before its change merges, and on the base after a merge."),
	kindLabels: z.record(name, name).describe("Item label (lower case) → kind name: the kind an item takes from a label of the repo's own, such as { \"bug\": \"fix\" }."),
	growthLabels: z.array(z.strictObject({ glob: name, label: name })).describe("A pull request that changes a file matching a glob carries its label, set when the pull request opens."),
	runBranchPrefix: branchPrefix.describe("Each run builds on the branch this prefix and its item id make."),
	claimPrefix: branchPrefix.describe("A claim is the first push of the branch this prefix and its item id make."),
	readyLabel: name.describe("The label that marks an issue ready for hum."),
	reviewCheck: name.describe("The base's required check whose pass on a merged head counts as a review of that change."),
	mergeMethod: z.enum(MERGE_METHODS).describe("How a released pull request merges."),
	alwaysPullRequest: z
		.boolean()
		.describe(
			"Whether every change hum lands on the base goes through a pull request: a run's change, an answer's or a learned path rule's commit. A cleared change's pull request merges itself once the base's required checks pass. False pushes a cleared change where the base's rules allow a push, as when the owner's token may bypass them. It needs a base on GitHub; elsewhere a change ends stuck.",
		),
	models: z.record(z.enum(TIERS), name).describe("The model id each tier of a kind's table runs on."),
	undeclaredRunsAlone: z
		.boolean()
		.describe(
			"Whether an item with no `touches:` line runs alone, as one that may change any file. Off, it runs beside other items: each run works in its own clone, and landing checks every change again on the newest base, where a change that no longer fits is built again up to conflictRebuilds times.",
		),
	conflictRebuilds: z
		.int()
		.nonnegative()
		.describe(
			"Times an item's change is built again from the newest base when it no longer rebases there or the checks fail there, as when another run changed the same files first, counted since the owner last answered; past them the change waits for the owner's review.",
		),
	maxFixRuns: z.int().nonnegative().describe("Fix runs an item gets after failed checks, counted since the owner last answered, before it ends stuck."),
	fixProofRuns: count.describe("Runs of a fix item's repro check on each side of the fix: each must fail where only the repro is in, and each must pass once the fix is in."),
	checkReruns: z.int().nonnegative().describe("Times a failing check runs again before its failure counts: a check that passes on any of these runs passes, so a flaky check spends no fix run and files no follow-up."),
	mergeTries: count.describe("Tries to merge a change when the base branch moves under it."),
	strictPaths: z.array(name).describe("Globs of data and secrets: a change touching one takes the strictest level."),
	launches: z
		.array(Launch)
		.describe("Raises a path to a level for a launch: between two dates, from 'from' up to 'until', or while the base branch matches 'base'."),
	sizeRange: z
		.strictObject({ changes: count, fewest: count, middle: fraction })
		.describe("A path's usual size: the middle share of the lines its last 'changes' merged changes touched. A change above it goes one level up; a path with fewer than 'fewest' changes has no range."),
	loosenedCheck: z
		.strictObject({ added: z.array(pattern), removed: z.array(pattern) })
		.describe("A change whose added or removed lines match one of these loosens a check and goes one level up; empty lists turn the rule off."),
	changeLabels: z
		.strictObject({ fixWindow: count, fixSubject: pattern, revertSubject: pattern, revertTrailer: pattern })
		.describe("How hum labels a merged change from git: reverted by a commit whose trailer names it or whose subject reverts its subject; fixed by a fix commit within the next 'fixWindow' merged changes on its files that names it or changes its lines."),
	historyDepth: count.describe("Commits of the base branch hum reads for size ranges and fix counts."),
	enginePackage: name.describe("The engine package whose pin hum guards: a changed line naming it in package.json or a lockfile takes the stricter level."),
	lockfiles: z.array(name).describe("Lockfiles where a changed line naming the engine package changes hum itself."),
	hookPaths: z.array(name).describe("Globs of tracked git hooks; a change to one changes hum itself."),
	diffLimit: count.describe("The most characters of a change's diff one prompt carries."),
	reviewReads: z
		.strictObject({ paths: z.array(z.string().min(1).refine(isInsideRepo, "a review path is a file or folder inside the repo, without a leading or trailing '/'")), maxBytes: count })
		.describe(
			"Files a fresh review run reads beside the item and the diff, as the base branch holds them, so a change cannot rewrite the rules that judge it: 'paths' every review reads, such as the repo's rules file or its folder of rules, then those an item names on a `reads: a, b` line. A path names a file or a folder, literally, never a glob; a folder stands for every file git tracks under it, and a file named twice is read once, at its first place. 'maxBytes' caps their text together, and the prompt names what the cap cut. A named path git does not track on the base, or a file under it that is not a regular file or that strictPaths marks, ends the item stuck, naming that file.",
		),
	failureTail: count.describe("The last characters of the checks' output a fix run reads."),
	kindMeanings: z.record(name, z.string().min(1)).describe("One line per kind saying what work it holds; the cheap model call reads these to pick an item's kind."),
	fallbackKind: name.describe("The kind an item runs as when neither its source nor the model call names one."),
	defaultKind: name.nullable().describe("The kind an item takes as its own when no label and no `Kind:` line name one, as for a work source whose items carry no labels: no model call and no question. null leaves such an item to the model call, then the fallback kind."),
	docsOnly: z
		.strictObject({ kind: name, paths: z.array(name) })
		.describe("The globs of prose: an item of this kind whose change touches a path outside them moves to its real kind, and a review's approval holds past a later change that touches only them."),
	undoableLevels: z.array(name).describe("Levels at which a choice that touches only the change's own files is made without the owner."),
	ownerBranchPrefix: branchPrefix.describe("The branch prefix of a pull request that lands a commit the owner wrote, such as an answer."),
	ownerLogins: z
		.array(name)
		.describe(
			"GitHub logins whose pull request reviews and comments are the owner's review notes, and whose issue comments hum reads as replies. hum also reads the issue comments of the repo's owner, the owning organisation's members and invited collaborators, and reads no one else's.",
		),
	kindFloors: z.record(name, name).describe("A kind's lowest risk level: its changes take at least this level, as in { \"check\": \"high\" }."),
	checkKind: name.describe("The kind of the work item filed for a rule that review notes repeat: it turns the notes into one check."),
	breakCheck: z.boolean().describe("Whether the repo's checks run on the base after each merge, so a test that breaks there files a follow-up item."),
	mergeRisk: z
		.strictObject({
			weights: z.record(z.enum(GRADED), z.number().positive()),
			cuts: z.tuple([z.number().positive(), z.number().positive()]),
		})
		.describe("How the alignment grade raises a level: each category's grade, 1 to 3, times its weight, averaged; when the alignment call's grades move the average across a cut, the level goes one step up."),
});

const SHIPPED_DEFAULTS = Shipped.parse(shippedConfig);

type Settings = typeof Shipped extends z.ZodObject<infer Fields> ? Fields : never;

const withShippedDefaults = (settings: Settings): { [Key in keyof Settings]: z.ZodDefault<Settings[Key]> } =>
	// SAFETY: `Object.fromEntries` loses the per-key types; each entry is its setting with its own shipped default.
	Object.fromEntries(Object.entries<z.ZodType>(settings).map(([key, setting]) => [key, setting.default(SHIPPED_DEFAULTS[key as keyof Settings])])) as never;

const Role = z.strictObject({
	file: name,
	purpose: z.enum(PURPOSES),
	skills: z.array(name),
	prepared: z.boolean().optional().describe("A row the owner talks to that runs the repo's code, as a spike does: hum runs the slot recipe's prepare once in the row's talk copy before the row starts."),
});

const Level = z.strictObject({
	name,
	review: z.enum(REVIEWS),
	release: z.enum(RELEASES),
	onBreak: z.enum(BREAKS),
});

export type Level = z.infer<typeof Level>;

const PathRule = z.strictObject({
	glob: name,
	level: name,
	proofs: z.record(name, name).optional(),
	limit: z.strictObject({ fixes: z.int().nonnegative(), of: count }).optional(),
});

export type PathRule = z.infer<typeof PathRule>;

export const HumConfig = z.strictObject({
	schemaVersion: z.literal(SCHEMA_VERSION),
	levels: z.array(Level).min(1),
	paths: z.array(PathRule),
	engine: name.optional(),
	roles: z.record(name, Role),
	events: z.record(name, z.strictObject({ source: name })),
	kinds: z.array(name).min(1),
	...withShippedDefaults(Shipped.shape),
});

export type HumConfig = z.infer<typeof HumConfig>;

const Transition = z.strictObject({
	target: name.optional(),
	guard: z.strictObject({ type: name, params: z.unknown().optional() }).optional(),
	actions: z.array(z.strictObject({ type: name, params: z.unknown().optional() })).optional(),
	description: z.string().optional(),
});

const Transitions = z
	.union([Transition, z.array(Transition)])
	.transform((value) => (Array.isArray(value) ? value : [value]));

const InteractionChoice = z.strictObject({ label: name, event: z.strictObject({ type: name }) });

const Interaction = z.strictObject({ label: name, choices: z.array(InteractionChoice).optional(), textEvent: name.optional() });

type Interaction = z.infer<typeof Interaction>;

const StateMetaFields = z.strictObject({
	interaction: Interaction.optional(),
	skip: z.strictObject({ target: name }).optional(),
	issue: z.enum(["merged", "filed"]).optional(),
	github: z.literal(true).optional(),
	lands: z.literal(true).optional(),
	skippable: z.literal(true).optional(),
	rule: z.string().optional(),
	name: z.string().optional(),
});

const StateMeta = StateMetaFields;

const StateNode = z.strictObject({
	type: z.enum(["atomic", "final"]).optional(),
	end: z.enum(["merged", "answer"]).optional(),
	description: z.string().optional(),
	tags: z.array(name).optional(),
	meta: StateMeta.optional(),
	invoke: z
		.strictObject({ src: name, onDone: Transitions.optional(), onError: Transitions.optional() })
		.optional(),
	on: z.record(name, Transitions).optional(),
	always: Transitions.optional(),
	after: z.record(z.string().regex(/^\d+$/), Transitions).optional(),
	engine: name.optional(),
	model: name.optional(),
	timeout: z.number().int().positive().optional(),
	onTimeout: Transitions.optional(),
	entry: z.array(z.strictObject({ type: name, params: z.unknown().optional() })).optional(),
	exit: z.array(z.strictObject({ type: name, params: z.unknown().optional() })).optional(),
});


const MachineJSON = z.strictObject({
	id: name,
	version: name,
	initial: name,
	states: z.record(name, StateNode),
});

type MachineJSON = z.infer<typeof MachineJSON>;

export const Kind = z.strictObject({
	tiers: z.array(
		z.strictObject({
			purpose: z.enum(PURPOSES),
			role: name.optional(),
			level: name.optional(),
			size: z.enum(SIZES).optional(),
			tier: z.enum(TIERS),
			effort: z.enum(EFFORTS),
		}),
	),
	stateMap: z.record(name, z.record(name, name)).optional(),
	machine: MachineJSON,
});

export type Kind = z.infer<typeof Kind>;
