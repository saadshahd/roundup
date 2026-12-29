import type { Host } from "./host.ts";
import type { Run } from "./saved.ts";

type Ended = {
	readonly landed: Set<number>;
	readonly unreviewed: Set<number>;
	readonly through: Map<number, Run>;
	readonly stopped: Set<number>;
	readonly stoppedAt: Map<number, number>;
	readonly deleting: Set<number>;
	readonly paging: Map<string, number>;
	readonly redraw: () => Promise<void>;
};

export const createEnded = (host: Pick<Host, "save" | "remove" | "load">, { landed, unreviewed, through, stopped, stoppedAt, deleting, paging, redraw }: Ended) => {
	const cleared = async (id: number): Promise<void> => {
		landed.delete(id);
		unreviewed.delete(id);
		through.delete(id);
		stopped.delete(id);
		stoppedAt.delete(id);
		deleting.delete(id);
		await host.save?.(id, undefined);
		await redraw();
	};

	return {
		cleared,

		keep: async (id: number): Promise<void> => {
			const at = (await host.load?.(id))?.endedAt;

			stopped.add(id);

			if (at !== undefined) stoppedAt.set(id, at);
		},

		deleteAsk: async (id: number): Promise<void> => {
			deleting.add(id);
			await redraw();
		},

		deleteCancel: async (id: number): Promise<void> => {
			deleting.delete(id);
			await redraw();
		},

		deleteDo: async (id: number): Promise<void> => {
			if (!deleting.has(id)) return;

			await host.remove?.(id);
			await cleared(id);
		},

		older: async (group: string): Promise<void> => {
			paging.set(group, (paging.get(group) ?? 0) + 1);
			await redraw();
		},

		newest: async (group: string): Promise<void> => {
			paging.delete(group);
			await redraw();
		},
	};
};
