import type { Host } from "./host.ts";
import { EVERY, judge } from "./issue-end.ts";
import type { Run } from "./saved.ts";

type Waiting = {
	readonly parked: Map<number, Run>;
	readonly persist: (id: number) => Promise<void>;
	readonly finish: (id: number) => Promise<void>;
	readonly ended: (id: number, run: Run, reviewed: boolean) => Promise<void>;
	readonly park: (id: number, run: Run, held: "stuck" | "cap", text: string, choices: readonly string[], cap?: undefined, why?: string) => Promise<void>;
};

const CAME = "Stop";

export const createIssueWait = (host: Host, { parked, persist, finish, ended, park }: Waiting) => {
	let ticks = 0;

	return {
		hold: async (id: number, run: Run): Promise<void> => {
			if (run.issue === undefined) return;

			run.issue.waiting = true;
			run.agent = undefined;
			parked.set(id, run);

			return finish(id);
		},

		recorded: async (id: number, run: Run, number: number): Promise<boolean> => {
			run.issue = { number };

			if (run.kind.machine.states[run.state]?.meta?.issue !== "filed") return false;

			await ended(id, run, true);

			return true;
		},

		tick: async (): Promise<void> => {
			ticks += 1;

			if (ticks % EVERY !== 0 || host.issues === undefined) return;

			const held = [...parked].filter(([, run]) => run.issue?.waiting === true);
			const numbers = [...new Set(held.flatMap(([, run]) => (run.issue === undefined ? [] : [run.issue.number])))];

			if (numbers.length === 0) return;

			const seen = await host.issues(numbers);

			for (const [id, run] of held) {
				const found = run.issue === undefined ? undefined : seen.get(run.issue.number);

				if (run.issue === undefined || found === undefined) continue;

				const verdict = judge(found);

				run.issue.prs = verdict.prs;

				if (verdict.link !== undefined && run.pr?.number !== verdict.link) {
					run.pr = { number: verdict.link, foreign: true };
					await host.linkPr?.(id, verdict.link, false);
				}

				if (verdict.end !== undefined) {
					run.issue.waiting = undefined;
					await ended(id, run, verdict.end === "landed" && run.stepPrs?.every((own) => own.approved) !== false);
				} else if (verdict.user !== undefined) {
					run.issue.waiting = undefined;
					await park(id, run, "stuck", `${verdict.user} Stop, or say what to do?`, [CAME], undefined, verdict.user);
				} else await persist(id);
			}
		},
	};
};
