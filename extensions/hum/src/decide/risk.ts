import picomatch from "picomatch";
import { quantile } from "simple-statistics";
import * as z from "zod";
import type { HumConfig, Launch, Level, PathRule } from "../schema.ts";

const OWN_PATHS = [".hum/**", "adapters/**", ".github/workflows/**", ".claude/**"] as const;

const Change = z
	.object({
		paths: z.array(z.string().min(1)).readonly(),
		files: z.array(z.object({ path: z.string().min(1), added: z.int().nonnegative(), removed: z.int().nonnegative() }).readonly()).readonly().optional(),
		size: z.int().nonnegative(),
		loosened: z.boolean(),
		pinChanged: z.boolean(),
	})
	.readonly();

export type Change = z.infer<typeof Change>;

const LABELS = ["reverted", "fixed", "clean"] as const;

export type Label = (typeof LABELS)[number];

export type PathHistory = {
	readonly sizes: readonly number[];
	readonly labels: readonly Label[];
};

export type Histories = ReadonlyMap<string, PathHistory>;

export type Policy = Pick<
	HumConfig,
	"levels" | "paths" | "strictPaths" | "launches" | "sizeRange" | "hookPaths"
>;

export type Moment = {
	readonly now: number;
	readonly base: string;
	readonly kindFloor?: string;
	readonly blocked?: readonly string[];
};

export type Step =
	| { readonly step: "path"; readonly glob: string; readonly level: string }
	| { readonly step: "launch"; readonly glob: string; readonly level: string }
	| {
			readonly step: "fix-limit";
			readonly glob: string;
			readonly level: string;
			readonly breaks: number;
			readonly limit: number;
		}
	| { readonly step: "data-or-secret"; readonly path: string }
	| { readonly step: "own-config"; readonly path: string }
	| { readonly step: "kind-floor"; readonly level: string }
	| { readonly step: "blocked-path"; readonly path: string }
	| { readonly step: "engine-pin" }
	| {
			readonly step: "size";
			readonly glob: string;
			readonly size: number;
			readonly usual: number;
		}
	| { readonly step: "loosened-check" }
	| { readonly step: "alignment" };

type SetsLevel = Extract<Step, { level: string }>;

export type Placement = {
	readonly level: Level;
	readonly unclear: readonly string[];
	readonly steps: readonly Step[];
};

const doesMatch = (glob: string, path: string): boolean =>
	picomatch(glob, { dot: true })(path);

const isStrictPath = (path: string, { strictPaths }: Pick<Policy, "strictPaths">): boolean => strictPaths.some((glob) => doesMatch(glob, path));

const isLaunchOn = (launch: Launch, { now, base }: Moment): boolean =>
	"base" in launch
		? doesMatch(launch.base, base)
		: Date.parse(launch.from) <= now && now < Date.parse(launch.until);

const breaksIn = (labels: readonly Label[], of: number): number =>
	labels.slice(0, of).filter((label) => label !== "clean").length;

export const usualSize = (
	sizes: readonly number[],
	{ changes, fewest, middle }: Policy["sizeRange"],
): number | undefined => {
	const recent = sizes.slice(0, changes);
	const upperShare = (1 + middle) / 2;

	return recent.length < fewest ? undefined : quantile([...recent], upperShare);
};

export const placeChange = (
	change: Change,
	policy: Policy,
	histories: Histories,
	moment: Moment,
): Placement => {
	const names = policy.levels.map(({ name }) => name);
	const strictest = names.length - 1;
	const rank = (name: string): number => names.indexOf(name);

	const above = (name: string): string =>
		names[Math.min(strictest, rank(name) + 1)] ?? name;

	const rulesOn = (path: string): readonly PathRule[] =>
		policy.paths.filter((rule) => doesMatch(rule.glob, path));

	const isStrict = (path: string): boolean => isStrictPath(path, policy);

	const isOwn = (path: string): boolean =>
		[...OWN_PATHS, ...policy.hookPaths].some((glob) => doesMatch(glob, path));

	const isUnclear = (path: string): boolean => rulesOn(path).length === 0 && !isStrict(path) && !isOwn(path);

	const touched = [
		...new Map(
			change.paths.flatMap(rulesOn).map((rule) => [rule.glob, rule]),
		).values(),
	];

	const ruleSteps = touched.flatMap((rule): SetsLevel[] => {
		const limit = rule.limit;

		const breaks = limit
			? breaksIn(histories.get(rule.glob)?.labels ?? [], limit.of)
			: 0;

		const isPastLimit = limit !== undefined && breaks > limit.fixes;

		return [
			{ step: "path", glob: rule.glob, level: rule.level },
			...(isPastLimit
				? [
						{
							step: "fix-limit",
							glob: rule.glob,
							level: above(rule.level),
							breaks,
							limit: limit.fixes,
						} as const,
					]
				: []),
		];
	});

	const kindFloorSteps: SetsLevel[] = moment.kindFloor === undefined ? [] : [{ step: "kind-floor", level: moment.kindFloor }];

	const launchSteps = policy.launches.flatMap((launch): SetsLevel[] =>
		isLaunchOn(launch, moment) &&
		change.paths.some((path) => doesMatch(launch.glob, path))
			? [{ step: "launch", glob: launch.glob, level: launch.level }]
			: [],
	);

	const floors: Step[] = [
		...change.paths.flatMap((path): Step[] =>
			isStrict(path) ? [{ step: "data-or-secret", path }] : [],
		),
		...change.paths.flatMap((path): Step[] =>
			isOwn(path) ? [{ step: "own-config", path }] : [],
		),
		...(change.pinChanged ? [{ step: "engine-pin" } as const] : []),
		...change.paths.flatMap((path): Step[] =>
			(moment.blocked ?? []).some((glob) => doesMatch(glob, path)) ? [{ step: "blocked-path", path }] : [],
		),
	];

	const oversized = touched.flatMap((rule): Step[] => {
		const usual = usualSize(
			histories.get(rule.glob)?.sizes ?? [],
			policy.sizeRange,
		);

		return usual !== undefined && change.size > usual
			? [{ step: "size", glob: rule.glob, size: change.size, usual }]
			: [];
	});

	const bumps: Step[] = [
		...oversized.slice(0, 1),
		...(change.loosened ? [{ step: "loosened-check" } as const] : []),
	];

	const highest = Math.max(
		0,
		...[...ruleSteps, ...launchSteps, ...kindFloorSteps].map(({ level }) => rank(level)),
	);

	const floored = floors.length > 0 ? strictest : highest;
	const level = policy.levels[Math.min(strictest, floored + bumps.length)];

	if (!level) throw new Error("a config has at least one level");

	return {
		level,
		unclear: change.paths.filter(isUnclear),
		steps: [...ruleSteps, ...launchSteps, ...kindFloorSteps, ...floors, ...bumps],
	};
};
