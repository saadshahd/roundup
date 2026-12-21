import picomatch from "picomatch";
import { type AnyActorLogic, type AnyStateMachine, createAsyncLogic, machineFromJSON } from "xstate";
import * as z from "zod";
import { Json } from "./json.ts";
import { type Kind, REVIEWS } from "./schema.ts";

const placeholder = createAsyncLogic({ run: async () => {} });

/** The paths the item's change touches as its machine runs: what a `touches` guard reads. */
type Touched = () => readonly string[];

/** Where no run is at hand, a guard has no change to read: the machine is broken, and the guard throws rather than pass or fail. */
const noChange: Touched = () => {
	throw new Error("a guard read the change's paths where no run is at hand");
};

const GUARD_PARAMS = {
	/** Passes when the change touches a path one of `paths` matches. */
	touches: z.strictObject({ paths: z.array(z.string().min(1)).min(1) }),
	/** Passes where a run can talk with the owner: hum's runs are Rail rows the owner sees. */
	talks: z.undefined(),
	clear: z.undefined(),
	/** Passes when the level the change was placed at has this `review`; fails before the change has a level. */
	reviews: z.strictObject({ review: z.enum(REVIEWS) }),
} as const;

/** What a kind's guards read as its machine runs: the paths the change touches, and whether a run can talk with the owner. */
type MachineReads = { readonly touched: Touched; readonly talks: boolean; readonly clear?: boolean | undefined; readonly review?: string | undefined };

/** Where no run is at hand: no change to read, and no run that talks. */
const NO_RUN: MachineReads = { touched: noChange, talks: false };

type Guard = (args: { readonly event: { readonly type: string } }, params: Json) => boolean;

/** The guards' implementations, reading the change and the runs through `reads`. */
const guardsOf = ({ touched, talks, clear, review }: MachineReads) => ({
	touches: (_, params) => {
		const { paths } = GUARD_PARAMS.touches.parse(params);

		return touched().some((path) => paths.some((glob) => picomatch(glob, { dot: true })(path)));
	},
	talks: () => talks,
	clear: () => clear === true,
	reviews: (_, params) => review !== undefined && GUARD_PARAMS.reviews.parse(params).review === review,
} satisfies Record<string, Guard>);

/** An actor for each source the kind's machine invokes: the one `sources` gives, else `fallback`. */
const invokedSources = (kind: Kind, fallback: AnyActorLogic, sources: Readonly<Record<string, AnyActorLogic>>): Record<string, AnyActorLogic> =>
	Object.fromEntries(Object.values(kind.machine.states).flatMap(({ invoke }) => (invoke ? [[invoke.src, sources[invoke.src] ?? fallback]] : [])));

/**
 * A kind's machine. `machineFromJSON` needs an actor for every `invoke.src`; any
 * `sources` not given stand in as placeholders, which is enough to check the graph.
 * Its guards read the change and the runs through `reads`; a guard that reads the change throws where none is given.
 * Throws with xstate's message when the machine is illegal.
 */
export const kindMachine = (kind: Kind, sources: Readonly<Record<string, AnyActorLogic>> = {}, reads: MachineReads = NO_RUN): AnyStateMachine => {
	// SAFETY: the zod machine schema is a subset of xstate's MachineJSON, and machineFromJSON validates the rest.
	return machineFromJSON(kind.machine as Parameters<typeof machineFromJSON>[0], { actors: invokedSources(kind, placeholder, sources), guards: guardsOf(reads) });
};

/** What a state's run ended with, or the event that reached the state: a run's `done` or `error`, else an event's type. */
type StepResult = "done" | "error" | (string & {});

type Transitions = NonNullable<NonNullable<Kind["machine"]["states"][string]["always"]>>;

/** The target of the first transition whose guard passes. */
const firstPassing = (transitions: Transitions | undefined, event: string, reads: MachineReads): string | undefined => {
	const guards: Record<string, Guard> = guardsOf(reads);

	const passes = ({ guard }: Transitions[number]): boolean => {
		if (guard === undefined) return true;

		const check = guards[guard.type];

		if (check === undefined) throw new Error(`the guard ${guard.type} is not one of hum's guards`);

		return check({ event: { type: event } }, Json.parse(guard.params ?? null));
	};

	return transitions?.find(passes)?.target;
};

/** The state the kind's machine moves to from `state` on the result: the first transition whose guard passes; undefined where the state has none. */
export const nextStep = (kind: Kind, state: string, result: StepResult, reads: MachineReads = NO_RUN): string | undefined => {
	const node = kind.machine.states[state];
	const transitions = result === "done" ? node?.invoke?.onDone : result === "error" ? node?.invoke?.onError : node?.on?.[result];

	return firstPassing(transitions, result, reads);
};

/** The state a state with no role and no question hands on to: the first `always` transition whose guard passes; undefined where the state has none. */
export const alwaysStep = (kind: Kind, state: string, reads: MachineReads): string | undefined => firstPassing(kind.machine.states[state]?.always, "", reads);

/** The events a state takes, which a step's Agent reports. */
export const eventsOf = (kind: Kind, state: string): string[] => Object.keys(kind.machine.states[state]?.on ?? {});

export const KIND_LINE = /^Kind:\s*(\S+)\s*$/m;

/** The kind a Todo's text names with a `Kind: <name>` line. */
export const declaredKind = (text: string): string | undefined => KIND_LINE.exec(text)?.[1];

/** HU73: the `defaultKind` setting names a kind a Todo with no `Kind:` line takes; "Ask", "Infer" (HU120) or nothing leaves it to the question or the inferring Agent. */
export const takenKind = (setting: string | undefined): string | undefined => (setting === "Ask" || setting === "Infer" ? undefined : setting);

export const interactionOf = (kind: Kind, state: string) => {
	const node = kind.machine.states[state];

	return node?.invoke === undefined ? node?.meta?.interaction : undefined;
};

const BUILD_LINE = /^[ \t]*(?:#+[ \t]*|\*\*)?(?:outcome|build|what to build)\b/im;

const DONE_LINE = /^[ \t]*(?:#+[ \t]*|\*\*)?(?:done when|done means|acceptance|definition of done)\b/im;

export const isClear = (body: string): boolean => BUILD_LINE.test(body) && DONE_LINE.test(body);

export const talksAt = (kind: Kind, state: string): boolean => kind.machine.states[state]?.tags?.includes("talk") === true;
