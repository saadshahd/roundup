import { UNREVIEWED } from "./ending.ts";
import type { Host } from "./host.ts";
import type { Run } from "./saved.ts";

type RunEnd = {
	readonly park: (id: number, run: Run, held: "stuck" | "cap", text: string, choices: readonly string[], cap?: undefined, why?: string) => Promise<void>;
	readonly finish: (id: number) => Promise<void>;
	readonly release: () => Promise<void>;
	readonly partsCheck: () => Promise<void>;
	readonly branchOf: (todo: number) => string;
	readonly unmoved: Map<number, Run>;
	readonly waiting: Set<number>;
	readonly landed: Set<number>;
	readonly unreviewed: Set<number>;
	readonly through: Map<number, Run>;
	readonly count: (run: Run, landed: boolean) => Promise<void>;
	readonly nameOf: (kind: Run["kind"]) => string;
	readonly keep: (id: number, run: Run) => Promise<boolean>;
};

const NO_PR = "No pull request: main does not need one";

export const createRunEnd = (host: Host, { park, finish, release, partsCheck, branchOf, unmoved, waiting, landed, unreviewed, through, count, nameOf, keep }: RunEnd) => async (id: number, run: Run, state: string | undefined): Promise<void> => {
	const node = state === undefined ? undefined : run.kind.machine.states[state];

	if (node?.tags?.includes("stuck")) {
		return park(id, run, "stuck", `The step ${run.state} ended stuck. Run again, or stop?`, ["Run again", "Stop"], undefined, `${run.state} ended stuck`);
	}

	if (node?.type !== "final") unmoved.set(id, run);

	if (node?.type === "final" && run.talks && (await keep(id, run))) return;

	if (node?.type === "final" && run.talks) {
		const left = (await host.unlanded?.(run.branch ?? branchOf(id))) ?? [];

		run.unlanded = left.length === 0 ? undefined : left;

		if ((run.merged === true && run.approved === undefined) || run.stepPrs?.some((own) => !own.approved) === true || run.parts?.some((part) => unreviewed.has(part.id)) === true) {
			run.endedAt ??= Date.now();
			unreviewed.add(id);
			await host.comment?.(id, UNREVIEWED);
		} else {
			if (run.merged === true) run.note = NO_PR;

			run.endedAt ??= Date.now();
			landed.add(id);
		}

		if (run.taken?.some(([, to]) => run.kind.machine.states[to]?.on?.merged !== undefined) === true) await count(run, !unreviewed.has(id));

		await host.learn?.(id, run, nameOf(run.kind)).catch(() => undefined);

		through.set(id, run);
		await host.complete(id);
		await host.hideAll?.(String(id));

		if (waiting.size > 0) await (await partsCheck(), release());
	}

	return finish(id);
};
