import picomatch from "picomatch";
import { EVENT_MEANINGS, REPRO_DONE } from "./events.ts";
import type { Host, TodoText } from "./host.ts";
import { alwaysStep, eventsOf, interactionOf } from "./machine.ts";
import type { Held } from "./chart.ts";
import type { Change } from "./decide/risk.ts";
import type { HumConfig, Kind } from "./schema.ts";
import type { Run } from "./saved.ts";
import type { StallCause } from "../../../packages/contracts/generated/extension_stall/StallCause";

type Config = HumConfig;

export const PROOF_MARK = "hum-proof: ";

export const FINISHED = "It finished";

export const reportsOf = (run: Run): string[] => {
	const node = run.kind.machine.states[run.state];

	if (node?.invoke === undefined) return [];

	if (node.invoke.onDone !== undefined) return run.talks || node.invoke.src === "repro" ? ["done"] : [];

	return eventsOf(run.kind, run.state);
};

export const finishing = (run: Run): string[] => {
	const invoke = run.kind.machine.states[run.state]?.invoke;

	if (invoke?.onDone === undefined) return eventsOf(run.kind, run.state);

	return invoke.src === "repro" ? [] : [FINISHED];
};

export const reads = (run: Run) => ({ touched: () => [], talks: run.talks, clear: run.clear, review: run.review });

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

export const modelOf = (config: Config, run: Run, role: string): string | undefined => {
	const purpose = config.roles[role]?.purpose;
	const rows = run.kind.tiers.filter((row) => row.purpose === purpose && row.size === undefined && (row.role === undefined || row.role === role) && (row.level === undefined || row.level === run.level?.name));
	const weight = (row: Kind["tiers"][number]) => (row.role === undefined ? 0 : 2) + (row.level === undefined ? 0 : 1);
	const best = rows.reduce<Kind["tiers"][number] | undefined>((top, row) => (top === undefined || weight(row) > weight(top) ? row : top), undefined);

	return best === undefined ? undefined : config.models[best.tier];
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

export const promptOf = async (host: Host, library: { readonly roles: Readonly<Record<string, string>>; readonly skills?: Readonly<Record<string, readonly string[]>> | undefined }, todo: TodoText, role: string, events: readonly string[]): Promise<string> => {
	const pads = await Promise.all(todo.refs.map(async (ref) => `## ${ref}\n${await host.pad(ref)}`));
	const thread = (await host.comments(todo.id)).filter((comment) => !comment.body.startsWith(PROOF_MARK));
	const skills = library.skills?.[role] ?? [];
	const reports = events.map((event) => `- \`rup hum step-ended --event ${event} --agent "$ROUNDUP_AGENT_ID"\`: ${event === "done" && role === "repro" ? REPRO_DONE : (EVENT_MEANINGS.get(event) ?? event)}`);

	return [
		library.roles[role] ?? `Step: ${role}`,
		...(skills.length === 0 ? [] : [`## Skills\nReach for ${skills.map((skill) => `\`${skill}\``).join(", ")}.`]),
		...(events.length > 0 ? [`## Report how the step went\nWhen the step ends, run exactly one of these. Add \`--check "<command>"\` to name the command that checks the change.\n${reports.join("\n")}`] : []),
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
