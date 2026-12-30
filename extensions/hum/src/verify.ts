import { enter } from "./chart.ts";
import { tailOf } from "./checks.ts";
import { type Moment, placeChange } from "./decide/risk.ts";
import type { Host } from "./host.ts";
import { isTyped, nextStep } from "./machine.ts";
import { recalled } from "./proof.ts";
import type { Wait } from "./panel.ts";
import type { Library, Run } from "./saved.ts";
import { HumConfig as Config, type Kind } from "./schema.ts";
import { movesKind, reads } from "./steps.ts";
import shipped from "../defaults/hum.json" with { type: "json" };

export type Verify = {
	readonly branchOf: (id: number) => string;
	readonly nameOf: (kind: Kind) => string;
	readonly config: ReturnType<typeof Config.parse>;
	readonly park: (id: number, run: Run, held: "stuck" | "cap", text: string, choices: readonly string[], cap?: Wait["cap"], why?: string) => Promise<void>;
	readonly waitChecks: (id: number, run: Run) => Promise<void>;
	readonly advance: (id: number, run: Run, to: string | undefined) => Promise<void>;
	readonly ask: (id: number, run: Run | undefined, text: string, choices: readonly string[]) => Promise<void>;
};

export const createVerify = (host: Host, library: Library, { branchOf, nameOf, config, park, waitChecks, advance, ask }: Verify) => {
	const runChecks = async (id: number, run: Run): Promise<void> => {
		if (isTyped(run.kind) && run.pr !== undefined) {
			const base = (await host.base?.()) ?? "";
			const required = (await host.requiredChecks?.(base)) ?? [];

			if (required.length > 0) return waitChecks(id, run);
		}

		const stuck = (why: string, brief: string) => park(id, run, "stuck", `${why} Run again, or stop?`, ["Run again", "Stop"], undefined, brief);
		const command = await host.checkCommand?.();

		if (command === undefined || host.runCheck === undefined) return stuck("check_missing: the Project has no check command; set one with project.setWorktrees.", "the Project has no check command");

		const branch = run.branch ?? branchOf(id);
		let ran = await host.runCheck({ command, branch, onBase: false });

		for (let again = 0; !ran.ok && again < shipped.checkReruns; again += 1) ran = await host.runCheck({ command, branch, onBase: false });

		if (ran.ok) {
			const change = await host.changes?.(branch);

			if (run.parts !== undefined) run.own = change !== undefined && change.paths.length > 0 ? true : undefined;

			if (change !== undefined) {
				const moved = isTyped(run.kind) ? undefined : movesKind(config, library, nameOf, run, change);

				if (moved !== undefined) {
					run.kind = moved;
					run.level = undefined;
					run.review = undefined;

					return advance(id, run, moved.machine.initial);
				}

				const moment: Moment = { now: Date.now(), base: (await host.base?.()) ?? "", kindFloor: config.kindFloors[nameOf(run.kind)] };
				const placed = placeChange(change, config, new Map(), moment);

				run.level = placed.level;
				run.review = placed.unclear.length > 0 && placed.level.review === "none" ? "agent" : placed.level.review;
			}

			return advance(id, run, nextStep(run.kind, run.state, "done", reads(run)));
		}

		const at = run.parts === undefined ? undefined : run.splitAt;

		if (!(await host.runCheck({ command, branch, onBase: at === undefined, at })).ok) return stuck(`The check \`${command}\` also fails on the base${at === undefined ? "" : " at the commit the Todo was split"}.`, "the check fails on the base too");

		run.failure = tailOf(ran.out, shipped.failureTail);

		return advance(id, run, nextStep(run.kind, run.state, "error", reads(run)));
	};

	const runProof = async (id: number, run: Run, gone: boolean): Promise<void> => {
		const proof = run.proof ?? (await recalled(host, id));
		const branch = run.branch ?? branchOf(id);

		if (proof === undefined || host.runCheck === undefined) return park(id, run, "stuck", "The repro step reported no check command. Run again, or stop?", ["Run again", "Stop"], undefined, "the repro step reported no check command");

		const reasons: string[] = [];

		for (let again = 0; again < shipped.fixProofRuns; again += 1) {
			const ran = await host.runCheck({ command: proof.check, branch, onBase: false, at: gone ? undefined : proof.commit });

			if (ran.ok === gone) continue;

			if (!gone) {
				enter(run, run.state, ["asking-repro"]);
				run.state = "asking-repro";
				await ask(id, run, `The repro's check \`${proof.check}\` passes without a fix, so it does not show the bug. Write what to try next.`, []);

				return;
			}

			reasons.push(`The check \`${proof.check}\` fails on the change:\n${tailOf(ran.out, shipped.failureTail)}`);

			break;
		}

		if (gone) {
			const paths = Object.keys(proof.files);
			const now = (await host.blobs?.(branch, paths)) ?? proof.files;
			const edited = paths.filter((path) => now[path] !== proof.files[path]);

			if (edited.length > 0) reasons.push(`The change edits the repro's files, which it must leave as the repro wrote them: ${edited.join(", ")}`);
		}

		if (reasons.length > 0) {
			run.failure = reasons.join("\n\n");

			return advance(id, run, nextStep(run.kind, run.state, "error", reads(run)));
		}

		return advance(id, run, nextStep(run.kind, run.state, "done", reads(run)));
	};

	return { runChecks, runProof };
};
