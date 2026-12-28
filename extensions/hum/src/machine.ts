import picomatch from "picomatch";
import { type AnyActorLogic, type AnyStateMachine, createAsyncLogic, machineFromJSON } from "xstate";
import * as z from "zod";
import { Json } from "./json.ts";
import { type Kind, REVIEWS } from "./schema.ts";

const placeholder = createAsyncLogic({ run: async () => {} });

type Touched = () => readonly string[];

const noChange: Touched = () => {
	throw new Error("a guard read the change's paths where no run is at hand");
};

const GUARD_PARAMS = {
	touches: z.strictObject({ paths: z.array(z.string().min(1)).min(1) }),
	talks: z.undefined(),
	clear: z.undefined(),
	reviews: z.strictObject({ review: z.enum(REVIEWS) }),
	alone: z.undefined(),
	skipped: z.strictObject({ step: z.string().min(1) }),
	counted: z.strictObject({ step: z.string().min(1), atLeast: z.int().positive() }),
} as const;

type MachineReads = { readonly touched: Touched; readonly talks: boolean; readonly clear?: boolean | undefined; readonly review?: string | undefined; readonly alone?: boolean | undefined; readonly skipped?: readonly string[] | undefined; readonly visits?: Readonly<Record<string, number>> | undefined };

const NO_RUN: MachineReads = { touched: noChange, talks: false };

type Guard = (args: { readonly event: { readonly type: string } }, params: Json) => boolean;

const guardsOf = ({ touched, talks, clear, review, alone, skipped, visits }: MachineReads) => ({
	touches: (_, params) => {
		const { paths } = GUARD_PARAMS.touches.parse(params);

		return touched().some((path) => paths.some((glob) => picomatch(glob, { dot: true })(path)));
	},
	talks: () => talks,
	clear: () => clear === true,
	alone: () => alone === true,
	skipped: (_, params) => skipped?.includes(GUARD_PARAMS.skipped.parse(params).step) === true,
	counted: (_, params) => {
		const { step, atLeast } = GUARD_PARAMS.counted.parse(params);

		return (visits?.[step] ?? 0) >= atLeast;
	},
	reviews: (_, params) => review !== undefined && GUARD_PARAMS.reviews.parse(params).review === review,
} satisfies Record<string, Guard>);

const invokedSources = (kind: Kind, fallback: AnyActorLogic, sources: Readonly<Record<string, AnyActorLogic>>): Record<string, AnyActorLogic> =>
	Object.fromEntries(Object.values(kind.machine.states).flatMap(({ invoke }) => (invoke ? [[invoke.src, sources[invoke.src] ?? fallback]] : [])));

export const kindMachine = (kind: Kind, sources: Readonly<Record<string, AnyActorLogic>> = {}, reads: MachineReads = NO_RUN): AnyStateMachine => {
	const states = Object.fromEntries(Object.entries(kind.machine.states).map(([name, { end, ...node }]) => [name, node]));

	// SAFETY: the zod machine schema is a subset of xstate's MachineJSON, and machineFromJSON validates the rest.
	return machineFromJSON({ ...kind.machine, states } as Parameters<typeof machineFromJSON>[0], { actors: invokedSources(kind, placeholder, sources), guards: guardsOf(reads) });
};

type StepResult = "done" | "error" | (string & {});

type Transitions = NonNullable<NonNullable<Kind["machine"]["states"][string]["always"]>>;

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

export const nextStep = (kind: Kind, state: string, result: StepResult, reads: MachineReads = NO_RUN): string | undefined => {
	const node = kind.machine.states[state];
	const transitions = result === "done" ? node?.invoke?.onDone : result === "error" ? node?.invoke?.onError : node?.on?.[result];

	return firstPassing(transitions, result, reads);
};

export const alwaysStep = (kind: Kind, state: string, reads: MachineReads): string | undefined => firstPassing(kind.machine.states[state]?.always, "", reads);

export const eventsOf = (kind: Kind, state: string): string[] => Object.keys(kind.machine.states[state]?.on ?? {});

export const KIND_LINE = /^Kind:\s*(\S+)\s*$/m;

export const declaredKind = (text: string): string | undefined => KIND_LINE.exec(text)?.[1];

export const takenKind = (setting: string | undefined): string | undefined => (setting === "Ask" || setting === "Infer" ? undefined : setting);

export const interactionOf = (kind: Kind, state: string) => {
	const node = kind.machine.states[state];

	return node?.invoke === undefined ? node?.meta?.interaction : undefined;
};

const BUILD_LINE = /^[ \t]*(?:#+[ \t]*|\*\*)?(?:outcome|build|what to build)\b/im;

const DONE_LINE = /^[ \t]*(?:#+[ \t]*|\*\*)?(?:done when|done means|acceptance|definition of done)\b/im;

export const isClear = (body: string): boolean => BUILD_LINE.test(body) && DONE_LINE.test(body);

export const talksAt = (kind: Kind, state: string): boolean => kind.machine.states[state]?.tags?.includes("talk") === true;

export const typedEnd = (kind: Kind): "merged" | "answer" | undefined => Object.values(kind.machine.states).find((node) => node.end !== undefined)?.end;

export const isTyped = (kind: Kind): boolean => typedEnd(kind) !== undefined;
