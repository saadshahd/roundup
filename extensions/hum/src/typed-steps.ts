import { enter } from "./chart.ts";
import type { Host } from "./host.ts";
import type { PrFrame } from "./landing.ts";
import { isTyped, nextStep } from "./machine.ts";
import type { Run } from "./saved.ts";
import type { PromptExtra } from "./steps.ts";
import { reads, settled } from "./steps.ts";

export const extraFor = async (host: Host, run: Run, role: string, branch: string): Promise<PromptExtra> => {
	const draftPath = isTyped(run.kind) && role === "draft" && host.draftPath !== undefined ? await host.draftPath(branch) : undefined;

	if (draftPath !== undefined) run.draft = draftPath;

	return { draftPath, pr: isTyped(run.kind) && role === "review" && run.pr !== undefined ? run.pr : undefined };
};

export const skipLateDone = (run: Run, from: string | undefined, via: string[]) => {
	let next = from === undefined ? undefined : settled(run, from, via);
	let skipped = false;

	if (isTyped(run.kind)) {
		while (next !== undefined && run.lateDone?.includes(next) === true) {
			const after = nextStep(run.kind, next, "done", reads(run));
			const target = after === undefined ? undefined : settled(run, after, via);

			if (target === next) break;

			next = target;
			skipped = true;
		}
	}

	return { next, skipped };
};

export const askTextOf = (run: Run, next: string, label: string): string => {
	if (!isTyped(run.kind)) return label;

	const latestNote = [...(run.handed ?? [])].reverse().find((one) => one.note !== undefined)?.note;
	const latestFile = [...(run.handed ?? [])].reverse().find((one) => one.file !== undefined)?.file ?? (next === "pick" ? run.draft : undefined);

	return [label, latestNote, latestFile].filter((one): one is string => one !== undefined && one !== "").join("\n");
};

export const draftMissing = async (host: Host, run: Run): Promise<boolean> => {
	if (!isTyped(run.kind) || run.state !== "pick" || run.draft === undefined || host.draftExists === undefined) return false;

	return !(await host.draftExists(run.draft));
};

export const rewindDraft = (run: Run): void => {
	const target = nextStep(run.kind, run.state, "answered", reads(run)) ?? "draft";
	const prev = run.visits?.[target];

	enter(run, run.state, [target]);

	if (run.visits !== undefined) {
		if (prev === undefined) delete run.visits[target];
		else run.visits[target] = prev;
	}

	run.state = target;
	run.draft = undefined;
	run.waiting = undefined;
};

export const checksReady = async (host: Host, run: Run, frame: PrFrame): Promise<"wait" | "pass" | "fail" | "other"> => {
	if (run.waitingChecks !== true || !isTyped(run.kind)) return "other";

	if (frame.state === "failed") {
		run.waitingChecks = undefined;

		return "fail";
	}

	if (frame.state !== "waiting") return "other";

	const base = (await host.base?.()) ?? "";
	const required = (await host.requiredChecks?.(base)) ?? [];

	if (required.length > 0 && required.every((name) => frame.passed.includes(name))) {
		run.waitingChecks = undefined;

		return "pass";
	}

	return "wait";
};

export const markTypedReport = async (host: Host, run: Run, branch: string, event: string, file: string | undefined): Promise<void> => {
	if (!isTyped(run.kind)) return;

	if (event === "approve" && run.kind.machine.states[run.state]?.invoke?.src === "review") run.reviewedHead = (await host.head?.(branch)) ?? run.pr?.head;

	if (run.state === "draft" && file !== undefined) run.draft = file;
};

export const clearFailureOnStart = (run: Run, role: string): void => {
	if (isTyped(run.kind) && role !== "review") run.failure = undefined;
};

export const isPickGoOn = (run: Run, event: string | undefined): boolean => event === "go-on" && isTyped(run.kind) && run.state === "pick";

type DraftDeps = {
	readonly close: (id: number) => Promise<void>;
	readonly parked: Map<number, Run>;
	readonly runs: Map<number, Run>;
	readonly startStep: (id: number, run: Run, answer?: string) => Promise<void>;
};

export const reaskIfMissing = async (host: Host, { close, parked, runs, startStep }: DraftDeps, id: number, run: Run): Promise<boolean> => {
	if (!(await draftMissing(host, run))) return false;

	rewindDraft(run);
	await close(id);
	parked.delete(id);
	runs.set(id, run);
	await startStep(id, run, "The draft file could not be opened; draw it again.");

	return true;
};
