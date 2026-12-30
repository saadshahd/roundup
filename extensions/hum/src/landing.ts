import { holdsMerge } from "./skip.ts";
import shipped from "../defaults/hum.json" with { type: "json" };
import { tailOf } from "./checks.ts";
import type { Host } from "./host.ts";
import { interactionOf, isTyped, nextStep } from "./machine.ts";
import { brief, UNPUSHED } from "./rows.ts";
import type { Run } from "./saved.ts";
import type { Kind } from "./schema.ts";
import { reads } from "./steps.ts";

const PUSH_AGAIN = "Push again";

const LAND_AGAIN = "Land again";

const FIX_PR = "fix-pr";

export type PrFrame = { readonly number: number; readonly head: string; readonly state: string; readonly approved: boolean; readonly passed: readonly string[]; readonly failed: readonly { readonly name: string; readonly link: string }[]; readonly changes: readonly string[]; readonly running?: readonly string[] | undefined };

type Moves = {
	readonly branchOf: (id: number, run: Run) => string;
	readonly persist: (id: number) => Promise<void>;
	readonly advance: (id: number, run: Run, to: string | undefined, agent?: string, answer?: string) => Promise<void>;
	readonly stick: (id: number, run: Run, text: string, again: string, why: string) => Promise<void>;
	readonly follow: (id: number, run: Run) => Promise<void>;
	readonly place: (id: number, run: Run, go: () => Promise<void>, retry: string) => Promise<void>;
	readonly asked: (id: number) => boolean;
	readonly ended: (id: number, run: Run, reviewed: boolean) => Promise<void>;
	readonly reviewCheck: string;
	readonly hold: (id: number, run: Run, text: string) => Promise<void>;
};

const fixingOf = (kind: Kind): string | undefined => Object.entries(kind.machine.states).find(([, node]) => node.invoke?.src === "fix")?.[0];

const stateWith = (kind: Kind, src: string): string | undefined => Object.entries(kind.machine.states).find(([, node]) => node.invoke?.src === src)?.[0];

const fixTargetOf = (kind: Kind, run: Run, source: "failed" | "changes" | "conflicts"): string | undefined => {
	if (!isTyped(kind)) return fixingOf(kind);

	const checks = stateWith(kind, "checks");
	const review = stateWith(kind, "review");
	const merge = Object.entries(kind.machine.states).find(([, node]) => node.on?.merged !== undefined)?.[0];
	const readsNow = reads(run);

	if (source === "failed" && checks !== undefined) return nextStep(kind, checks, "error", readsNow);

	if (source === "changes" && review !== undefined) return nextStep(kind, review, "request-changes", readsNow);

	if (source === "conflicts" && merge !== undefined) {
		const fromMerge = nextStep(kind, merge, "failed", readsNow);

		if (fromMerge !== undefined) return fromMerge;
	}

	return (checks === undefined ? undefined : nextStep(kind, checks, "error", readsNow)) ?? (review === undefined ? undefined : nextStep(kind, review, "request-changes", readsNow));
};

export const createLanding = (host: Host, { branchOf, persist, advance, stick, follow, place, asked, ended, reviewCheck, hold }: Moves) => {
	const push = async (id: number, run: Run): Promise<void> => {
		const base = (await host.base?.()) ?? "";

		await persist(id);

		try {
			await host.pushBase?.(base);
		} catch (error) {
			const why = error instanceof Error ? error.message : String(error);

			return stick(id, run, `The change landed on ${base} here, and ${base} is not on the remote: ${why}. ${PUSH_AGAIN}, or stop?`, PUSH_AGAIN, `${UNPUSHED}: ${why}`);
		}

		run.merged = true;

		return advance(id, run, nextStep(run.kind, run.state, "merged", reads(run)));
	};

	const openPr = async (id: number, run: Run, branch: string, base: string, closes: boolean, arm: boolean): Promise<void> => {
		const todo = await host.todo(id);

		if (isTyped(run.kind)) await host.commit?.(branch, todo.title);

		await host.push?.(branch);

		const { number, missingLabels = [] } = await host.openPr({ branch, base, title: todo.title, body: todo.body, todo: id });

		run.pr = { number, head: await host.head?.(branch) };
		await persist(id);

		if (arm) await arms(id, run);

		await host.linkPr?.(id, number, closes);

		if (missingLabels.length > 0) await host.comment?.(id, `The pull request lacks the label ${missingLabels.join(", ")}, which the repository does not have.`);
	};

	const arms = async (id: number, run: Run): Promise<void> => {
		const { pr } = run;

		if (pr === undefined || pr.armed === true) return;

		await host.armAutoMerge(pr.number);
		pr.armed = true;
		await persist(id);
	};

	const open = async (id: number, run: Run, branch: string, base: string): Promise<void> => {
		await openPr(id, run, branch, base, true, true);

		return follow(id, run);
	};

	const built = async (id: number, run: Run, to: string | undefined): Promise<void> => {
		const states = run.kind.machine.states;

		if (!run.talks || !isTyped(run.kind) || to === undefined || states[run.state]?.invoke?.src !== "build" || states[to]?.invoke?.src === "split") return;

		const base = (await host.base?.()) ?? "";

		if (host.requiresPr === undefined || host.push === undefined || host.linkPr === undefined || !(await host.requiresPr(base))) return;

		const branch = branchOf(id, run);
		const { pr } = run;

		if (pr === undefined || pr.again === "open") return openPr(id, run, branch, base, false, false);

		return pushed(id, run, branch, pr);
	};

	const pushed = async (id: number, run: Run, branch: string, pr: NonNullable<Run["pr"]>): Promise<void> => {
		const head = await host.head?.(branch);

		if (head === undefined || head === pr.head) return;

		await host.commit?.(branch, (await host.todo(id)).title);
		await host.push?.(branch);
		pr.head = head;

		if (isTyped(run.kind) && run.reviewedHead !== undefined && head !== run.reviewedHead) {
			run.approved = undefined;
			run.reviewedHead = undefined;
		}

		await persist(id);
	};

	const recheck = async (id: number, run: Run, to: string | undefined): Promise<string | undefined> => {
		const { pr } = run;

		if (!run.talks || !isTyped(run.kind) || pr === undefined || to === undefined) return to;

		const src = run.kind.machine.states[run.state]?.invoke?.src;
		const isMerge = run.kind.machine.states[run.state]?.on?.merged !== undefined;

		if (src === undefined || src === "build" || src === "checks" || src === "review" || src === "fix" || src === "split" || src === "parts" || isMerge) return to;

		const branch = branchOf(id, run);
		const head = await host.head?.(branch);

		if (head === undefined || head === pr.head) return to;

		await host.push?.(branch);
		pr.head = head;
		run.approved = undefined;
		run.reviewedHead = undefined;
		run.lateDone = [...(run.lateDone ?? []).filter((step) => step !== run.state), run.state];
		await persist(id);

		return stateWith(run.kind, "checks") ?? stateWith(run.kind, "review") ?? to;
	};

	const armed = async (id: number, run: Run, branch: string, base: string): Promise<void> => {
		if (run.pr === undefined || run.pr.again === "open") await openPr(id, run, branch, base, false, false);
		else await pushed(id, run, branch, run.pr);

		if (holdsMerge(run) && run.pr !== undefined) return hold(id, run, `Merge PR #${run.pr.number} yourself: GitHub asks for an approving review, and the review step was skipped.`);

		await arms(id, run);

		return follow(id, run);
	};

	const update = async (id: number, run: Run, branch: string, pr: NonNullable<Run["pr"]>): Promise<void> => {
		const head = await host.head?.(branch);

		if (head !== undefined && head === pr.head) {
			pr.again = "fix";

			return stick(id, run, `The fix step left the branch as it was, so pull request #${pr.number} is unchanged. Run again, or stop?`, "Run again", `the fix step changed nothing on pull request #${pr.number}`);
		}

		try {
			await host.push?.(branch);
		} catch (error) {
			const why = error instanceof Error ? error.message : String(error);

			pr.again = "fix";
			run.failure = `The push to pull request #${pr.number} failed: ${why}`;

			return stick(id, run, `The push to pull request #${pr.number} failed: ${why}. Run again, or stop?`, "Run again", `push refused: ${brief(why)}`);
		}

		pr.head = head;
		pr.again = undefined;

		return follow(id, run);
	};

	const refused = async (go: () => Promise<void>, stuck: (why: string, words: string) => Promise<void>): Promise<void> => {
		try {
			return await go();
		} catch (error) {
			const why = error instanceof Error ? error.message : String(error);

			return stuck(`The pull request could not go on: ${why}.`, `pull request refused: ${brief(why)}`);
		}
	};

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

		if (isTyped(run.kind) && run.reviewedHead !== undefined) {
			const head = (await host.head?.(branch)) ?? run.pr?.head;

			if (head !== undefined && head !== run.reviewedHead) {
				const review = stateWith(run.kind, "review");

				run.approved = undefined;
				run.reviewedHead = undefined;

				if (review !== undefined) return advance(id, run, review);
			}
		}

		if (host.base === undefined) return stuck("The step left no Worktree to land.", "landing refused: the step left no Worktree");

		const base = await host.base();

		if (host.requiresPr !== undefined && (await host.requiresPr(base))) {
			if (host.push === undefined || host.linkPr === undefined) return stuck(`${base} needs a pull request, and this Mac cannot open one.`, `landing refused: ${base} needs a pull request`);

			const { pr } = run;

			if (isTyped(run.kind)) return refused(() => armed(id, run, branch, base), stuck);

			if (pr !== undefined && pr.again !== "open") return refused(() => update(id, run, branch, pr), stuck);

			return refused(() => open(id, run, branch, base), stuck);
		}

		if (run.last === undefined || host.land === undefined) return stuck("The step left no Worktree to land.", "landing refused: the step left no Worktree");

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

	const rebuild = async (id: number, run: Run, conflict: string): Promise<void> => {
		const base = (await host.base?.()) ?? "";

		run.conflict = undefined;
		run.failure = undefined;

		return advance(id, run, fixingOf(run.kind) ?? run.kind.machine.initial, undefined, `${conflict} Run \`git rebase ${base}\` in this Worktree, settle each conflict so the change still does its work on ${base}, and finish the rebase.`);
	};

	const fixOn = (id: number, run: Run, target?: string): (() => Promise<void>) => () => advance(id, run, target ?? fixingOf(run.kind) ?? run.kind.machine.initial);

	const fixPr = async (id: number, run: Run, pr: NonNullable<Run["pr"]>, text: string, source: "failed" | "changes" | "conflicts"): Promise<void> => {
		const fixing = fixTargetOf(run.kind, run, source);

		if (fixing === undefined) {
			pr.again = undefined;

			return stick(id, run, `${text}\nNo step of this kind fixes it. Run again, or stop?`, "Run again", `pull request #${pr.number} needs a fix and the kind has no fix step`);
		}

		run.failure = text;
		run.waitingChecks = undefined;
		pr.head = await host.head?.(branchOf(id, run));
		pr.again = "fix";

		return place(id, run, fixOn(id, run, fixing), FIX_PR);
	};

	const bring = async (id: number, run: Run, pr: NonNullable<Run["pr"]>): Promise<void> => {
		const branch = branchOf(id, run);
		const base = (await host.base?.()) ?? "";

		try {
			const { conflicts } = (await host.bring?.(branch, base)) ?? { conflicts: ["the base could not be brought in on this Mac"] };

			if (conflicts.length > 0) return fixPr(id, run, pr, `git stopped bringing ${base} into the branch; these files conflict: ${conflicts.join(", ")}. A merge is in progress in this Worktree: settle each conflict so the change still does its work on ${base}, and finish the merge.`, "conflicts");

			await host.push?.(branch);
			pr.head = await host.head?.(branch);
			pr.again = undefined;

			if (isTyped(run.kind) && run.reviewedHead !== undefined && pr.head !== undefined && pr.head !== run.reviewedHead) {
				const review = stateWith(run.kind, "review");

				run.approved = undefined;
				run.reviewedHead = undefined;

				if (review !== undefined && run.kind.machine.states[run.state]?.on?.merged !== undefined) return place(id, run, () => advance(id, run, review), FIX_PR);
			}

			return persist(id);
		} catch (error) {
			const why = error instanceof Error ? error.message : String(error);

			pr.again = "fix";
			run.failure = `Bringing ${base} into the branch failed: ${why}`;

			return stick(id, run, `Bringing ${base} into the branch failed: ${why}. Run again, or stop?`, "Run again", `base not brought in: ${brief(why)}`);
		}
	};

	const heard = async (id: number, run: Run, frame: PrFrame): Promise<void> => {
		const pr = run.pr;

		if (pr === undefined) return;

		if (frame.state === "merged") {
			const own = run.approved !== undefined && (await host.patchId?.(branchOf(id, run))) === run.approved;

			return ended(id, run, (frame.approved || frame.passed.includes(reviewCheck) || own) && run.stepPrs?.every((step) => step.approved) !== false);
		}

		if (frame.state === "closed") {
			pr.again = "open";
			run.held = undefined;

			return stick(id, run, `PR #${pr.number} was closed without a merge`, "Run again", `PR #${pr.number} was closed without a merge`);
		}

		if (isTyped(run.kind) && run.reviewedHead !== undefined && frame.head !== run.reviewedHead && !asked(id)) {
			const review = stateWith(run.kind, "review");

			run.approved = undefined;
			run.reviewedHead = undefined;
			pr.head = frame.head;

			if (review !== undefined && run.kind.machine.states[run.state]?.on?.merged !== undefined) return place(id, run, () => advance(id, run, review), FIX_PR);
		}

		const key = `${frame.state}@${frame.head}`;

		if (frame.state === "waiting" || asked(id) || pr.acted === key) return;

		pr.acted = key;

		if (frame.state === "failed") return fixPr(id, run, pr, `The required checks failed on pull request #${pr.number}:\n${frame.failed.map(({ name, link }) => `- ${name}: ${link}`).join("\n")}`, "failed");

		if (frame.state === "changes") return fixPr(id, run, pr, `A reviewer asked for changes on pull request #${pr.number}:\n${frame.changes.map((link) => `- ${link}`).join("\n")}`, "changes");

		return bring(id, run, pr);
	};

	const retryOf = (id: number, run: Run, picked: string): (() => Promise<void>) | undefined => {
		const { conflict } = run;

		if (picked === FIX_PR || picked === "Run again" && run.pr?.again === "fix") return fixOn(id, run);

		if (picked === "Run again" && run.pr?.again === "open") {
			return () => {
				run.pr = undefined;

				return merge(id, run, run.state);
			};
		}

		if (picked === PUSH_AGAIN) return () => push(id, run);

		if (picked === LAND_AGAIN) return () => merge(id, run, run.state);

		return picked === "Run again" && conflict !== undefined ? () => rebuild(id, run, conflict) : undefined;
	};

	return { merge, built, recheck, retryOf, heard, arm: arms };
};
