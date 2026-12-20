import picomatch from "picomatch";
import { EVENT_MEANINGS } from "./events.ts";
import type { Host, TodoText } from "./host.ts";
import { alwaysStep, interactionOf } from "./machine.ts";
import type { Change } from "./decide/risk.ts";
import type { HumConfig, Kind } from "./schema.ts";
import type { Run } from "./saved.ts";

type Config = HumConfig;

export const PROOF_MARK = "hum-proof: ";

export const reads = (run: Run) => ({ touched: () => [], talks: run.talks, clear: run.clear, review: run.review });

/** Follows the `always` transitions of states that run no role and ask nothing, to the first state that does. */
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

/** HU67: the model of the most specific `tiers` row for the step's purpose and the change's level; a row naming the role or the level beats one that omits it, and a step before the change has a level takes a row with none. */
export const modelOf = (config: Config, run: Run, role: string): string | undefined => {
	const purpose = config.roles[role]?.purpose;
	const rows = run.kind.tiers.filter((row) => row.purpose === purpose && row.size === undefined && (row.role === undefined || row.role === role) && (row.level === undefined || row.level === run.level?.name));
	const weight = (row: Kind["tiers"][number]) => (row.role === undefined ? 0 : 2) + (row.level === undefined ? 0 : 1);
	const best = rows.reduce<Kind["tiers"][number] | undefined>((top, row) => (top === undefined || weight(row) > weight(top) ? row : top), undefined);

	return best === undefined ? undefined : config.models[best.tier];
};

/** HU67: a docs Todo whose change touches a path outside `docsOnly.paths` takes the fallback kind, on the same branch. */
export const movesKind = (config: Config, library: { readonly kinds: Readonly<Record<string, Kind>> }, nameOf: (kind: Kind) => string, run: Run, change: Change): Kind | undefined => {
	const { kind, paths } = config.docsOnly;

	if (nameOf(run.kind) !== kind || change.paths.every((path) => paths.some((glob) => picomatch(glob, { dot: true })(path)))) return undefined;

	return library.kinds[config.fallbackKind];
};

export const fixesSinceAnswer = (run: Run): number => {
	const since = run.log.lastIndexOf("answered") + 1;

	return run.fixRuns.filter((at) => at >= since).length;
};

export const promptOf = async (host: Host, library: { readonly roles: Readonly<Record<string, string>>; readonly skills?: Readonly<Record<string, readonly string[]>> | undefined }, todo: TodoText, role: string, events: readonly string[], onEvents: boolean): Promise<string> => {
	const pads = await Promise.all(todo.refs.map(async (ref) => `## ${ref}\n${await host.pad(ref)}`));
	const thread = (await host.comments(todo.id)).filter((comment) => !comment.body.startsWith(PROOF_MARK));
	const skills = library.skills?.[role] ?? [];
	const reports = events.map((event) => `- \`rup hum step-ended --event ${event} --agent "$ROUNDUP_AGENT_ID"\`: ${EVENT_MEANINGS.get(event) ?? event}`);

	return [
		library.roles[role] ?? `Step: ${role}`,
		...(skills.length === 0 ? [] : [`## Skills\nReach for ${skills.map((skill) => `\`${skill}\``).join(", ")}.`]),
		...(onEvents ? [`## Report how the step went\nWhen the step ends, run exactly one of these. Add \`--check "<command>"\` to name the command that checks the change.\n${reports.join("\n")}`] : []),
		`# ${todo.title}\n${todo.body}`,
		...pads,
		...(thread.length === 0 ? [] : [`## Comments\n${thread.map((comment) => `- ${comment.author}: ${comment.body}`).join("\n")}`]),
	].join("\n\n");
};
