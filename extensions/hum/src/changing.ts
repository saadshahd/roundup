import { enter } from "./chart.ts";
import type { Host } from "./host.ts";
import type { PrFrame } from "./landing.ts";
import { nextStep, typedEnd } from "./machine.ts";
import { typeNames } from "./pick.ts";
import { accounted } from "./parts.ts";
import type { Kind } from "./schema.ts";
import { accepted, kindAndVersion, reads, settled } from "./steps.ts";
import type { Changed, Library, Run } from "./saved.ts";

const MADE = "Work already made";

const KEEP = "Keep it open";

const CLOSE = "Close it";

const END_TURN = "The user chose another type of work for this Todo. End your turn now and make no further changes.";

type Going = "draft" | "answer" | "other";

const goingOf = (kind: Kind): Going => (kind.machine.states.draft !== undefined ? "draft" : typedEnd(kind) === "answer" ? "answer" : "other");

const TABLE = {
	draft: ["Turns into a draft PR and waits. The build goes on from it after your pick.", "No longer counts: a changed PR is reviewed again.", "Stops after this turn. A new Agent makes the draft."],
	answer: ["Stays open and nobody merges it. Hum asks you to keep or close it once you have the answer.", undefined, "Stops after this turn. A new Agent looks into it."],
	other: ["The build goes on from it.", "Counts until the PR changes.", "Stops after this turn. A new Agent goes on."],
} as const;

const madeOf = (going: Going, at: { readonly pr: boolean; readonly agent: boolean }): string[] => {
	const [pr, review, agent] = TABLE[going];

	return [...(at.pr && pr !== undefined ? [`PR: ${pr}`] : []), ...(at.pr && review !== undefined ? [`Its review: ${review}`] : []), ...(at.agent && agent !== undefined ? [`Its Agent: ${agent}`] : [])];
};

type Seat = {
	readonly host: Host;
	readonly library: Library;
	readonly runs: Map<number, Run>;
	readonly parked: Map<number, Run>;
	readonly unmoved: Map<number, Run>;
	readonly idle: Set<number>;
	readonly landed: ReadonlySet<number>;
	readonly unreviewed: ReadonlySet<number>;
	readonly open: ReadonlyMap<number, unknown>;
	readonly nameOf: (kind: Kind) => string;
	readonly close: (id: number) => Promise<void>;
	readonly persist: (id: number) => Promise<void>;
	readonly finish: (id: number) => Promise<void>;
	readonly starts: (go: () => Promise<void>) => Promise<void>;
	readonly startStep: (id: number, run: Run) => Promise<void>;
	readonly heard: (id: number, run: Run, frame: PrFrame) => Promise<void>;
	readonly ask: (id: number, run: Run, text: string, choices: readonly string[]) => Promise<void>;
	readonly end: (id: number, run: Run, state: string | undefined) => Promise<void>;
};

const mergedFrame = (run: Run): PrFrame => ({ number: run.pr?.number ?? 0, head: run.pr?.head ?? "", state: "merged", approved: false, passed: [], failed: [], changes: [] });

export const readied = async (host: Host, run: Run): Promise<void> => {
	if (run.changed?.drafted !== true || run.pr === undefined) return;

	await host.readyPr?.(run.pr.number);
	run.changed = { ...run.changed, drafted: undefined };
};

export const createChanging = ({ host, library, runs, parked, unmoved, idle, landed, unreviewed, open, nameOf, close, persist, finish, starts, startStep, heard, ask, end }: Seat) => {
	const firstStep = (run: Run): string | undefined => {
		let state = settled(run, run.kind.machine.initial);

		for (let hops = 0; state !== undefined && run.skipped?.includes(state) === true && hops < Object.keys(run.kind.machine.states).length; hops += 1) {
			const after: string | undefined = nextStep(run.kind, state, "done", reads(run)) ?? nextStep(run.kind, state, "go-on", reads(run));

			state = after === undefined ? undefined : settled(run, after);
		}

		return state;
	};

	const change = async (id: number, to: string): Promise<boolean> => {
		const run = runs.get(id) ?? parked.get(id);
		const kind = library.kinds[to];

		if (run === undefined || kind === undefined || !accepted(library) || run.keeping === true || !typeNames(library).includes(to)) return false;

		if (open.has(id) && run.partAsk !== undefined) return false;

		if (run.held === "stuck" && run.agent === undefined && run.issue?.waiting !== true) return true;

		if (unmoved.has(id)) return true;

		const from = kindAndVersion(nameOf(run.kind)).kind;

		if (from === to || !accounted(run.parts, landed, unreviewed)) return true;

		const pr = run.pr?.number;

		if (pr !== undefined) {
			await host.disarmAutoMerge?.(pr);

			if ((await host.prState?.(pr)) === "merged") {
				await close(id);

				return void (await heard(id, run, mergedFrame(run))), true;
			}
		}

		const agent = run.agent;

		if (agent !== undefined) {
			await host.send(agent, END_TURN);
			await host.stop?.(agent);
		}

		const going = goingOf(kind);

		if (pr !== undefined && going === "draft") await host.draftPr?.(pr);

		const drafted = pr !== undefined && (going === "draft" || run.changed?.drafted === true) ? true : undefined;
		const states = Object.keys(kind.machine.states);
		const kept = (run.skipped ?? []).filter((step) => states.includes(step));
		const skipped = run.issue !== undefined && states.includes("issue") ? [...new Set([...kept, "issue"])] : kept;
		const made: Changed = { from, pr, drafted, made: madeOf(going, { pr: pr !== undefined, agent: agent !== undefined }) };
		const skips = Object.fromEntries(Object.entries(run.skips ?? {}).filter(([step]) => states.includes(step)));

		await close(id);
		runs.delete(id);
		parked.delete(id);
		unmoved.delete(id);
		idle.delete(id);

		const next: Run = { ...run, kind, state: kind.machine.initial, agent: undefined, last: undefined, agents: undefined, waiting: undefined, unreported: undefined, held: undefined, why: undefined, moving: undefined, pending: undefined, partAsk: undefined, splitAt: undefined, failure: undefined, conflict: undefined, visits: undefined, taken: undefined, entered: undefined, left: undefined, since: undefined, skipped, skips, changed: made, pick: { by: "you", why: `You chose it. Hum had picked ${from}.` }, fixRuns: [], version: undefined };

		if (going === "draft") Object.assign(next, { approved: undefined, reviewedHead: undefined });

		const first = firstStep(next);

		enter(next, "queued", first === undefined || first === next.state ? [next.state] : [next.state, first]);

		if (first === undefined || kind.machine.states[first]?.invoke === undefined) {
			next.state = first ?? next.state;
			parked.set(id, next);

			return await finish(id), true;
		}

		next.state = first;
		runs.set(id, next);
		await persist(id);
		await starts(() => startStep(id, next));

		return true;
	};

	const keeping = async (id: number, run: Run): Promise<boolean> => {
		const pr = run.changed?.pr;

		if (pr === undefined || typedEnd(run.kind) !== "answer") return false;

		run.keeping = true;
		parked.set(id, run);
		await ask(id, run, `Pull request #${pr} stays open and nobody merges it. Keep it open, or close it?`, [KEEP, CLOSE]);
		await finish(id);

		return true;
	};

	const kept = async (id: number, run: Run, picked: string): Promise<void> => {
		const pr = run.changed?.pr;

		if (pr === undefined || ![KEEP, CLOSE].includes(picked)) return ask(id, run, `Pull request #${pr ?? 0} stays open. Keep it open, or close it?`, [KEEP, CLOSE]);

		run.keeping = undefined;
		run.changed = run.changed === undefined ? undefined : { ...run.changed, pr: undefined };
		parked.delete(id);

		if ((await host.prState?.(pr)) === "merged") return heard(id, run, mergedFrame(run));

		if (picked === CLOSE) {
			await host.closePr?.(pr);
			run.pr = undefined;
		}

		return end(id, run, "done");
	};

	const taken = async (id: number, answer: { readonly choice?: string | undefined; readonly text?: string | undefined }): Promise<boolean> => {
		if (answer.choice !== undefined && (await change(id, answer.choice))) return true;

		const run = runs.get(id) ?? parked.get(id);

		if (run?.keeping !== true) return false;

		await close(id);
		await kept(id, run, answer.choice ?? answer.text ?? "");

		return true;
	};

	return { taken, keeping };
};
