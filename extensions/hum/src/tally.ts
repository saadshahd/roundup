import type { Host } from "./host.ts";
import type { Kind } from "./schema.ts";
import type { Run, Tally } from "./saved.ts";
import { addTimes, joinPast } from "./usual.ts";

type Counted = { readonly kind: string; readonly landed: boolean };

export const createTally = (host: Host, nameOf: (kind: Kind) => string) => {
	let kept: Tally | undefined;
	const stops = new Map<number, Counted>();
	const stoppedPr = new Set<number>();

	const read = async (): Promise<Tally> => (kept ??= (await host.tally?.read()) ?? {});

	const count = async (kind: string, landed: boolean, sign: 1 | -1, timed?: Run): Promise<void> => {
		const was = (await read())[kind] ?? { ended: 0, landed: 0 };

		const times = timed === undefined ? was : addTimes(was, timed);

		kept = { ...(await read()), [kind]: { ended: Math.max(0, was.ended + sign), landed: Math.max(0, was.landed + (landed ? sign : 0)), steps: times.steps, total: times.total } };
		await host.tally?.write(kept);
	};

	const needsPr = async (): Promise<boolean> => {
		try {
			const base = await host.base?.();

			return base === undefined ? false : ((await host.requiresPr?.(base)) ?? false);
		} catch {
			return false;
		}
	};

	const joined = async (): Promise<Tally> => joinPast(await read(), await host.past?.());

	return {
		stoppedPr,
		joined,
		read,
		needsPr,
		ended: (run: Run, landed: boolean) => count(nameOf(run.kind), landed, 1, run),
		stopped: (id: number) => stops.get(id),
		dropped: async (id: number, run: Run): Promise<void> => {
			stops.set(id, { kind: nameOf(run.kind), landed: false });
			await count(nameOf(run.kind), false, 1);
		},
		given: async (id: number): Promise<void> => {
			const counted = stops.get(id) ?? (await host.load?.(id))?.counted;

			stops.delete(id);
			stoppedPr.delete(id);

			if (counted !== undefined) await count(counted.kind, counted.landed, -1);
		},
		stands: (pr: NonNullable<Run["pr"]>, frame: { readonly approved: boolean; readonly passed: readonly string[]; readonly running?: readonly string[] | undefined }): boolean => {
			const was = pr.standing;

			pr.standing = frame.approved ? "merge" : (frame.running === undefined ? frame.passed.length === 0 : frame.running.length > 0) ? "checks" : "review";

			return was !== pr.standing;
		},
	};
};
