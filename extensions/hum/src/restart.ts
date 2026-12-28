import { savedKind } from "./types.ts";
import type { Host } from "./host.ts";
import { isTyped, nextStep, talksAt } from "./machine.ts";
import { revived } from "./closing.ts";
import type { Wait } from "./panel.ts";
import type { Library, Pending, Run, Saved } from "./saved.ts";
import type { Kind } from "./schema.ts";
import { adoptable, reads } from "./steps.ts";

export type Restart = {
	readonly state: {
		readonly runs: Map<number, Run>;
		readonly parked: Map<number, Run>;
		readonly answered: Map<number, { run: Run; go: () => Promise<void> }>;
		readonly continuing: Map<number, Run>;
		readonly chosen: Map<number, Kind>;
		readonly kindAsked: Set<number>;
		readonly onCi: Map<number, { step: string; branch: string }>;
		readonly queue: number[];
		readonly waiting: Set<number>;
	};
	readonly show: (id: number, run: Run | undefined, text: string, choices: readonly string[], cap?: Wait["cap"]) => Promise<void>;
	readonly guarded: (id: number, run: Run, go: () => Promise<void>) => Promise<boolean>;
	readonly persist: (id: number) => Promise<void>;
	readonly rerun: (id: number, run: Run) => Promise<void>;
	readonly retryOf: (id: number, run: Run, picked: string) => (() => Promise<void>) | undefined;
	readonly advance: (id: number, run: Run, to: string | undefined, agent?: string, answer?: string) => Promise<void>;
	readonly unreportedStop: (id: number, run: Run) => Promise<void>;
	readonly strand: (id: number, run: Run, cause: string) => Promise<void>;
	readonly reaskDraft: (id: number, run: Run) => Promise<boolean>;
	readonly startStep: (id: number, run: Run) => Promise<void>;
	readonly starts: (go: () => Promise<void>) => Promise<void>;
};

export const createRestart = (host: Host, library: Library, { state, show, guarded, persist, rerun, retryOf, advance, unreportedStop, strand, reaskDraft, startStep, starts }: Restart) => {
	const { runs, parked, answered, continuing, chosen, kindAsked, onCi, queue, waiting } = state;

	const queueAgain = (id: number, run: Run, pending: Pending): void => {
		if (pending.again === "step") answered.set(id, { run, go: () => rerun(id, run) });
		else if (pending.again === "continue") continuing.set(id, run);
		else if (pending.again === "fresh") chosen.set(id, run.kind);
		else if (pending.retry !== undefined) {
			const retry = retryOf(id, run, pending.retry);

			if (retry !== undefined) answered.set(id, { run, go: retry });
		} else if (pending.event !== undefined) {
			const { event, said } = pending;

			answered.set(id, { run, go: () => advance(id, run, nextStep(run.kind, run.state, event, reads(run)), undefined, said) });
		}

		queue.push(id);
	};

	const take = async (id: number, saved: Saved | undefined): Promise<boolean> => {
		if (saved?.ci !== undefined) {
			onCi.set(id, saved.ci);

			return true;
		}

		if (saved?.kindAsked === true && saved.ask !== undefined) {
			kindAsked.add(id);
			await show(id, undefined, saved.ask.text, saved.ask.choices);

			return true;
		}

		const kind = saved?.run === undefined ? undefined : savedKind(library, saved.run);

		if (saved?.run === undefined || kind === undefined) return false;

		const run = revived(saved.run, kind);

		if (run.pending !== undefined) {
			parked.set(id, run);
			queueAgain(id, run, run.pending);

			return true;
		}

		if (saved.ask !== undefined) await show(id, run, saved.ask.text, saved.ask.choices, saved.ask.cap);

		if (run.parts !== undefined && run.held === undefined && run.agent === undefined && run.kind.machine.states[run.state]?.invoke?.src === "parts") {
			parked.set(id, run);
			waiting.add(id);

			return true;
		}

		const following = run.pr !== undefined && saved.ask === undefined && run.held === undefined && run.agent === undefined && (run.kind.machine.states[run.state]?.on?.merged !== undefined || run.waitingChecks === true);

		(following || saved.ask !== undefined || run.held !== undefined || run.unreported !== undefined && run.talks && !talksAt(kind, run.state) ? parked : runs).set(id, run);

		if (following) return true;

		if (saved.ask !== undefined && isTyped(kind) && run.state === "pick" && (await reaskDraft(id, run))) return true;

		await guarded(id, run, async () => {
			const adopted = saved.ask === undefined && run.agent === undefined ? await adoptable(host, await host.todo(id), run) : undefined;

			if (adopted !== undefined) {
				run.agent = run.last = adopted;
				run.agents = { ...run.agents, [run.state]: adopted };
				run.log.push("run");
				await persist(id);
			} else if (saved.ask === undefined && run.held === undefined && run.agent !== undefined) {
				const cause = await host.ended?.(run.agent);

				if (cause === "agent_exit" && run.talks && !talksAt(run.kind, run.state)) await unreportedStop(id, run);
				else if (cause !== undefined) await strand(id, run, cause);
			} else if (saved.ask === undefined && run.agent === undefined) {
				await starts(() => startStep(id, run));
			}
		});

		return true;
	};

	return { queueAgain, take };
};
