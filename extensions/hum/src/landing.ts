import shipped from "../defaults/hum.json" with { type: "json" };
import { tailOf } from "./checks.ts";
import type { Host } from "./host.ts";
import { interactionOf, nextStep } from "./machine.ts";
import { brief, UNPUSHED } from "./rows.ts";
import type { Run } from "./saved.ts";
import type { Kind } from "./schema.ts";
import { reads } from "./steps.ts";

/** What the owner picks to go on with a landing the remote held back (HU134). */
const PUSH_AGAIN = "Push again";

const LAND_AGAIN = "Land again";

type Moves = {
	readonly branchOf: (id: number, run: Run) => string;
	readonly persist: (id: number) => Promise<void>;
	readonly advance: (id: number, run: Run, to: string | undefined, agent?: string, answer?: string) => Promise<void>;
	/** Holds the run `stuck` on a question whose choices are `again` and Stop; `why` is the row's words. */
	readonly stick: (id: number, run: Run, text: string, again: string, why: string) => Promise<void>;
};

const fixingOf = (kind: Kind): string | undefined => Object.entries(kind.machine.states).find(([, node]) => node.invoke?.src === "fix")?.[0];

/** The last step of a kind on this Mac: the change goes onto the base, and the base onto its remote. */
export const createLanding = (host: Host, { branchOf, persist, advance, stick }: Moves) => {
	/** HU66: a landing is done once the base is on the remote; until then the row says why and asks. */
	const push = async (id: number, run: Run): Promise<void> => {
		const base = (await host.base?.()) ?? "";

		await persist(id);

		try {
			await host.pushBase?.(base);
		} catch (error) {
			const why = error instanceof Error ? error.message : String(error);

			return stick(id, run, `The change landed on ${base} here, and ${base} is not on the remote: ${why}. ${PUSH_AGAIN}, or stop?`, PUSH_AGAIN, `${UNPUSHED}: ${why}`);
		}

		return advance(id, run, nextStep(run.kind, run.state, "merged", reads(run)));
	};

	/** HU66: the change lands through roundup's Landing, or through a pull request where the base requires one. */
	const merge = async (id: number, run: Run, state: string): Promise<void> => {
		run.state = state;
		await persist(id);

		const stuck = (why: string, words: string) => stick(id, run, `${why} Run again, or stop?`, "Run again", words);
		const branch = branchOf(id, run);

		if (run.approved !== undefined && (await host.patchId?.(branch)) !== run.approved) {
			const review = Object.keys(run.kind.machine.states).find((name) => interactionOf(run.kind, name)?.choices?.some((choice) => choice.event.type === "owner-approved"));

			run.approved = undefined;

			if (review !== undefined) return advance(id, run, review);
		}

		if (run.last === undefined || host.land === undefined || host.base === undefined) return stuck("The step left no Worktree to land.", "landing refused: the step left no Worktree");

		const base = await host.base();

		if (host.requiresPr !== undefined && (await host.requiresPr(base))) {
			if (host.push === undefined || host.linkPr === undefined) return stuck(`${base} needs a pull request, and this Mac cannot open one.`, `landing refused: ${base} needs a pull request`);

			const todo = await host.todo(id);

			await host.push(branch);

			const { number, missingLabels = [] } = await host.openPr({ branch, base, title: todo.title, body: todo.body, todo: id });

			await host.armAutoMerge(number);
			await host.linkPr(id, number);

			return stuck(`Pull request #${number} is open and merges itself once ${base}'s checks pass; roundup completes the Todo then.${missingLabels.length > 0 ? ` It lacks the label ${missingLabels.join(", ")}, which the repository does not have.` : ""}`, `pull request #${number} is open, waiting for its checks`);
		}

		try {
			await host.syncBase?.(base);
		} catch (error) {
			const why = error instanceof Error ? error.message : String(error);

			return stick(id, run, `The change is ready and not landed: ${why}. ${LAND_AGAIN}, or stop?`, LAND_AGAIN, `not landed: ${why}`);
		}

		const landing = await host.land(run.last);

		if ("merged" in landing) return push(id, run);

		const [code = "", ...detail] = landing.refused.split(": ");
		const said = detail.join(": ");

		if (code === "landing_conflict") {
			run.conflict = `The change no longer rebases on ${base}; these files conflict: ${said}.`;

			return stuck(run.conflict, `landing refused: the change no longer rebases on ${base}`);
		}

		const fixing = fixingOf(run.kind);

		if (code === "check_failed" && fixing !== undefined) {
			run.failure = tailOf(said, shipped.failureTail);

			return advance(id, run, fixing);
		}

		return stuck(landing.refused, `landing refused: ${brief(said || landing.refused)}`);
	};

	/** HU134: the owner asked for the change again after a conflict, so an Agent puts it on the base as it is now. */
	const rebuild = async (id: number, run: Run, conflict: string): Promise<void> => {
		const base = (await host.base?.()) ?? "";

		run.conflict = undefined;
		run.failure = undefined;

		return advance(id, run, fixingOf(run.kind) ?? run.kind.machine.initial, undefined, `${conflict} Run \`git rebase ${base}\` in this Worktree, settle each conflict so the change still does its work on ${base}, and finish the rebase.`);
	};

	/** What a held run does on the owner's choice, when that choice is a landing's own. */
	const retryOf = (id: number, run: Run, picked: string): (() => Promise<void>) | undefined => {
		const { conflict } = run;

		if (picked === PUSH_AGAIN) return () => push(id, run);

		if (picked === LAND_AGAIN) return () => merge(id, run, run.state);

		return picked === "Run again" && conflict !== undefined ? () => rebuild(id, run, conflict) : undefined;
	};

	return { merge, retryOf };
};
