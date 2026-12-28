import type { Host } from "./host.ts";
import type { PrFrame } from "./landing.ts";
import { nextStep } from "./machine.ts";
import type { Run } from "./saved.ts";
import { reads } from "./steps.ts";
import type { createTally } from "./tally.ts";

type Own = {
	readonly parked: Map<number, Run>;
	readonly persist: (id: number) => Promise<void>;
	readonly finish: (id: number) => Promise<void>;
	readonly branchOf: (id: number, run: Run) => string;
	readonly resume: (id: number, run: Run, go: () => Promise<void>, pending: { readonly event: string }) => Promise<void>;
	readonly advance: (id: number, run: Run, to: string | undefined, agent?: string, answer?: string) => Promise<void>;
	readonly stands: ReturnType<typeof createTally>["stands"];
	readonly redraw: () => Promise<void>;
	readonly reviewCheck: string;
};

export const createStepPr = (host: Host, { parked, persist, finish, branchOf, resume, advance, stands, redraw, reviewCheck }: Own) => ({
	lands: (run: Run): boolean => run.kind.machine.states[run.state]?.meta?.lands === true && host.publish !== undefined,

	open: async (id: number, run: Run): Promise<void> => {
		const base = (await host.base?.()) ?? "";
		const branch = branchOf(id, run);
		const own = `${branch}-${run.state}`;
		const todo = await host.todo(id);

		await host.commit?.(branch, todo.title);
		await host.publish?.(branch, own);

		const { number } = await host.openPr({ branch: own, base, title: `${todo.title}: ${run.kind.machine.states[run.state]?.description ?? run.state}`, body: todo.body });

		await host.armAutoMerge(number);
		run.stepPr = { number, step: run.state };
		run.agent = undefined;
		parked.set(id, run);
		await persist(id);

		return finish(id);
	},

	heard: async (id: number, run: Run, frame: PrFrame): Promise<void> => {
		const { stepPr } = run;

		if (stepPr === undefined) return;

		if (frame.state === "merged") {
			run.stepPrs = [...(run.stepPrs ?? []), { number: stepPr.number, approved: frame.approved || frame.passed.includes(reviewCheck) }];
			run.stepPr = undefined;

			return resume(
				id,
				run,
				async () => {
					const base = (await host.base?.()) ?? "";

					await host.syncBase?.(base);
					await host.bring?.(branchOf(id, run), base);

					return advance(id, run, nextStep(run.kind, run.state, "done", reads(run)));
				},
				{ event: "done" },
			);
		}

		const sent =
			frame.state === "closed" ? `Pull request #${stepPr.number} was closed without a merge.`
			: frame.state === "failed" ? `The required checks failed on pull request #${stepPr.number}:\n${frame.failed.map(({ name, link }) => `- ${name}: ${link}`).join("\n")}`
			: frame.state === "changes" ? `A reviewer asked for changes on pull request #${stepPr.number}:\n${frame.changes.map((link) => `- ${link}`).join("\n")}`
			: undefined;

		if (sent === undefined) {
			if (stands(stepPr, frame)) await redraw();

			return;
		}

		run.stepPr = undefined;

		return resume(id, run, () => advance(id, run, run.state, undefined, sent), { event: "done" });
	},
});
