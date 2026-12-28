import type { Host } from "./host.ts";
import type { Run } from "./saved.ts";

type Ending = {
	readonly parked: Map<number, Run>;
	readonly runs: Map<number, Run>;
	readonly through: Map<number, Run>;
	readonly landed: Set<number>;
	readonly unreviewed: Set<number>;
	readonly stoppedPr: Set<number>;
	readonly persist: (id: number) => Promise<void>;
	readonly settle: () => Promise<void>;
	readonly finish: (id: number) => Promise<void>;
	readonly release: () => Promise<void>;
	readonly hasWaiting: () => boolean;
	readonly count: (run: Run, landed: boolean) => Promise<void>;
};

export const UNREVIEWED = "Merged, not reviewed: no reviewer approved this change before it merged.";

export const createEnding = (host: Host, { stoppedPr, parked, runs, through, landed, unreviewed, persist, settle, finish, release, hasWaiting, count }: Ending) => ({
	follow: async (id: number, run: Run): Promise<void> => {
		run.held = undefined;
		run.why = undefined;
		parked.set(id, run);

		return finish(id);
	},

	conclude: async (id: number, run: Run, reviewed: boolean): Promise<void> => {
		parked.delete(id);
		runs.delete(id);
		const first = !through.has(id);

		run.endedAt ??= Date.now();
		through.set(id, run);

		if (first) await count(run, reviewed);

		if (reviewed) landed.add(id);
		else {
			unreviewed.add(id);
			await host.comment?.(id, UNREVIEWED);
		}

		await persist(id);
		await settle();

		if (hasWaiting()) await release();
	},

	openPr: async (id: number, run: Run | undefined): Promise<void> => {
		if (run?.pr === undefined) return;

		stoppedPr.add(id);
		await host.comment?.(id, `Pull request #${run.pr.number} is still open and can still merge.`);
	},
});
