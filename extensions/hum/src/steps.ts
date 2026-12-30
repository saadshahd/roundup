import picomatch from "picomatch";
import shippedConfig from "../defaults/hum.json" with { type: "json" };
import { EVENT_MEANINGS, REPRO_DONE } from "./events.ts";
import type { Host, StepSpawn, TodoText } from "./host.ts";
import { alwaysStep, eventsOf, interactionOf, isTyped } from "./machine.ts";
import type { Held } from "./chart.ts";
import type { Change } from "./decide/risk.ts";
import type { HumConfig, Kind } from "./schema.ts";
import type { Handed, Library, Run } from "./saved.ts";
import type { StallCause } from "../../../packages/contracts/generated/extension_stall/StallCause";

type Config = HumConfig;

export const PROOF_MARK = "hum-proof: ";

export const FINISHED = "It finished";

export const reportsOf = (run: Run): string[] => {
	const node = run.kind.machine.states[run.state];

	if (node?.invoke === undefined) return [];

	if (node.invoke.onDone !== undefined) {
		const base = run.talks || node.invoke.src === "repro" ? ["done"] : [];

		return isTyped(run.kind) ? [...base, ...eventsOf(run.kind, run.state)] : base;
	}

	return eventsOf(run.kind, run.state);
};

export const finishing = (run: Run): string[] => {
	const invoke = run.kind.machine.states[run.state]?.invoke;

	if (invoke?.onDone === undefined) return eventsOf(run.kind, run.state);

	return invoke.src === "repro" ? [] : [FINISHED];
};

export const reads = (run: Run) => ({ touched: () => [], talks: run.talks, clear: run.clear, review: run.review, alone: run.parts !== undefined && run.fixRuns.length === 0 && run.own !== true, skipped: run.skipped, visits: run.visits });

export const settled = (run: Run, from: string, via: string[] = []): string | undefined => {
	let state: string | undefined = from;

	for (let hops = 0; state !== undefined && hops <= Object.keys(run.kind.machine.states).length; hops += 1) {
		const node = run.kind.machine.states[state];

		if (node?.invoke !== undefined || node?.always === undefined || interactionOf(run.kind, state) !== undefined) return state;

		state = alwaysStep(run.kind, state, reads(run));

		if (state !== undefined) via.push(state);
	}

	return state;
};

const SHIPPED_MODELS = shippedConfig.models;

const ENGINES_NAMING_TIERS = ["claude-code", "agy"];

export type Choice = { engine?: string; model?: string; bare?: true };

export const choiceOf = (config: Config, run: Run, role: string): Choice => {
	const purpose = config.roles[role]?.purpose;
	const rows = run.kind.tiers.filter((row) => row.purpose === purpose && row.size === undefined && (row.role === undefined || row.role === role) && (row.level === undefined || row.level === run.level?.name));
	const weight = (row: Kind["tiers"][number]) => (row.role === undefined ? 0 : 2) + (row.level === undefined ? 0 : 1);
	const best = rows.reduce<Kind["tiers"][number] | undefined>((top, row) => (top === undefined || weight(row) > weight(top) ? row : top), undefined);
	const node = run.kind.machine.states[run.state];
	const engine = node?.engine ?? config.engine;
	const tierName = best === undefined ? undefined : SHIPPED_MODELS[best.tier];
	const projectModel = best === undefined ? undefined : config.models[best.tier];
	const fromProject = node?.engine === undefined || node.engine === config.engine;
	const model = node?.model ?? (fromProject ? projectModel : tierName);
	const named = model !== undefined && node?.model === undefined && model === tierName;

	if (named && engine !== undefined && !ENGINES_NAMING_TIERS.includes(engine)) return { engine, bare: true };

	const choice: Choice = {};

	if (engine !== undefined) choice.engine = engine;

	if (model !== undefined) choice.model = model;

	return choice;
};

export const startedOn = async (host: Host, id: number, choice: Choice, params: StepSpawn): Promise<{ readonly id: string } | { readonly refused: string }> => {
	if (choice.bare === true && choice.engine !== undefined && host.comment !== undefined) {
		const note = `hum names no model for ${choice.engine}, so this step runs on its default model.`;

		if (!(await host.comments(id)).some((comment) => comment.body === note)) await host.comment(id, note);
	}

	try {
		return await host.spawn(params);
	} catch (error) {
		return { refused: error instanceof Error ? error.message : "the Agent could not start." };
	}
};

export const movesKind = (config: Config, library: { readonly kinds: Readonly<Record<string, Kind>> }, nameOf: (kind: Kind) => string, run: Run, change: Change): Kind | undefined => {
	const { kind, paths } = config.docsOnly;

	if (nameOf(run.kind) !== kind || change.paths.every((path) => paths.some((glob) => picomatch(glob, { dot: true })(path)))) return undefined;

	return library.kinds[config.fallbackKind];
};

export const fixesSinceAnswer = (run: Pick<Held, "log" | "fixRuns">): number => {
	const since = (run.log ?? []).lastIndexOf("answered") + 1;

	return (run.fixRuns ?? []).filter((at) => at >= since).length;
};

const NOTE_LIMIT = 1000;

export const refusal = (state: string, takes: readonly string[], event: string, note: string | undefined): string | undefined => {
	if (!takes.includes(event)) return `the step ${state} takes ${takes.length === 0 ? "no events" : `only ${takes.join(", ")}`}, not ${event}`;

	if (note !== undefined && note.length > NOTE_LIMIT) return `the note is ${note.length} characters; it takes at most ${NOTE_LIMIT}`;

	return undefined;
};

export const handing = (run: Pick<Run, "state" | "handed">, report: Omit<Handed, "step">): Handed[] | undefined =>
	Object.values(report).some((value) => value !== undefined) ? [...(run.handed ?? []), { step: run.state, ...report }] : run.handed;

export type PromptExtra = {
	readonly draftPath?: string | undefined;
	readonly pr?: { readonly number: number; readonly head?: string | undefined } | undefined;
};

export const promptOf = async (host: Host, library: { readonly roles: Readonly<Record<string, string>>; readonly skills?: Readonly<Record<string, readonly string[]>> | undefined }, todo: TodoText, role: string, events: readonly string[], handed: readonly Handed[] = [], extra: PromptExtra = {}): Promise<string> => {
	const pads = await Promise.all(todo.refs.map(async (ref) => `## ${ref}\n${await host.pad(ref)}`));
	const thread = (await host.comments(todo.id)).filter((comment) => !comment.body.startsWith(PROOF_MARK));
	const skills = library.skills?.[role] ?? [];
	const reports = events.map((event) => `- \`extension_run\` with extension \`hum\`, command \`step-ended\` and args \`[{"key":"event","value":"${event}"}]\`; with no roundup tools, \`rup hum step-ended --event ${event} --agent "$ROUNDUP_AGENT_ID"\`: ${event === "done" && role === "repro" ? REPRO_DONE : (EVENT_MEANINGS.get(event) ?? event)}`);

	return [
		library.roles[role] ?? `Step: ${role}`,
		...(skills.length === 0 ? [] : [`## Skills\nReach for ${skills.map((skill) => `\`${skill}\``).join(", ")}.`]),
		...(extra.draftPath === undefined ? [] : [`## Draft file\nWrite the draft to \`${extra.draftPath}\` (inside the Worktree's git folder, so no commit holds it).`]),
		...(extra.pr === undefined ? [] : [`## Pull request\nReview pull request #${extra.pr.number}${extra.pr.head === undefined ? "" : ` at head ${extra.pr.head}`}.`]),
		...(events.length > 0 ? [`## Report how the step went\nWhen the step ends, run exactly one of these. Add \`--check "<command>"\` to name the command that checks the change; add \`--note "<text>"\`, \`--issue <number>\` or \`--file <path>\` to hand on what the next steps need.\n${reports.join("\n")}`] : []),
		...(handed.length === 0 ? [] : [`## Earlier steps reported\n${handed.map((one) => `- ${one.step}:${one.note === undefined ? "" : ` ${one.note}`}${one.issue === undefined ? "" : ` Issue ${one.issue}.`}${one.file === undefined ? "" : ` File ${one.file}.`}`).join("\n")}`]),
		`# ${todo.title}\n${todo.body}`,
		...pads,
		...(thread.length === 0 ? [] : [`## Comments\n${thread.map((comment) => `- ${comment.author}: ${comment.body}`).join("\n")}`]),
	].join("\n\n");
};

const SILENCE: Record<StallCause, string> = {
	"never-started": "it has not started",
	"asking-at-startup": "it asks a question at startup and waits for an answer in its Terminal",
	quiet: "it has shown no activity for ten minutes",
	waiting: "it has waited with no sign of life for ten minutes",
};

export const silence = (cause: StallCause, waitingOn: readonly string[]) => ({
	why: cause === "waiting" && waitingOn.length > 0 ? `it waits on ${waitingOn.join(", ")} and has shown no sign of life for ten minutes` : SILENCE[cause],
	late: cause === "quiet" || cause === "waiting",
});

export const NAME_OF_SOURCE = new Map<string, string>([["ideate", "Talk"], ["shape", "Talk"], ["plan", "Plan"], ["plan-after-talk", "Plan"], ["split", "Plan"], ["parts", "Parts"], ["build", "Build"], ["repro", "Build"], ["confirm", "Build"], ["fix", "Fix"], ["review", "Review"]]);

export const wholeOf = (id: number, ...held: ReadonlyMap<number, Run>[]): number | undefined => held.flatMap((each) => [...each]).find(([, run]) => run.parts?.some((part) => part.id === id) === true)?.[0];

export const groupOf = (todo: TodoText, parent?: number) => {
	const tail = parent === undefined ? "" : `, part of #${parent}`;

	return { key: String(todo.id), name: `${`#${todo.id} ${todo.title}`.slice(0, 42 - tail.length)}${tail}` };
};

export const agentName = (todo: TodoText, run: Run): string => {
	const src = run.kind.machine.states[run.state]?.invoke?.src ?? "";

	return `#${todo.id} ${isTyped(run.kind) && src === "review" ? "Reviewer" : (NAME_OF_SOURCE.get(src) ?? "Talk")}`;
};

export const adoptable = async (host: Host, todo: TodoText, run: Run): Promise<string | undefined> => {
	const found = await host.started?.(String(todo.id), agentName(todo, run));

	return found === undefined || found === run.last || Object.values(run.agents ?? {}).includes(found) ? undefined : found;
};

const entryOf = (kinds: Readonly<Record<string, Kind>> | undefined, kind: Kind): string | undefined => Object.entries(kinds ?? {}).find(([, known]) => known === kind)?.[0];

export const nameIn = (library: Library, kind: Kind): string => entryOf(library.versions, kind) ?? entryOf(library.kinds, kind) ?? "";

export const noteReply = (run: Run, answer: string | undefined): void => {
	if (answer !== undefined && run.pr !== undefined && run.merged !== true) run.replies = [...(run.replies ?? []), Date.now()];
};

export const accepted = (library: Library): boolean => Object.keys(library.versions ?? {}).length > 0;

export const kindAndVersion = (key: string): { kind: string; version?: number } => {
	const at = key.lastIndexOf("@");
	const version = at < 0 ? Number.NaN : Number(key.slice(at + 1));

	return Number.isInteger(version) ? { kind: key.slice(0, at), version } : { kind: key };
};
