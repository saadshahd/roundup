import { savedKind } from "./types.ts";
import type { Host, StepSpawn } from "./host.ts";
import { declaredKind, isTyped, KIND_LINE, nextStep, talksAt } from "./machine.ts";
import { fileParts } from "./parting.ts";
import { partsOf } from "./split.ts";
import { reads, type Choice } from "./steps.ts";
import { brief } from "./rows.ts";
import type { Kind } from "./schema.ts";
import type { Library, Run, Saved } from "./saved.ts";

type Answer = { readonly text?: string; readonly choice?: string };

type Parting = {
	readonly park: (id: number, run: Run, held: "stuck" | "cap", text: string, choices: readonly string[], cap?: undefined, why?: string) => Promise<void>;
	readonly persist: (id: number) => Promise<void>;
	readonly wait: (id: number, run: Run) => Promise<void>;
};

type Committing = {
	readonly branchOf: (id: number, run: Run) => string;
	readonly stick: (id: number, run: Run, why: string) => Promise<void>;
};

const COMMIT_TRIES = 3;

export const revived = (saved: NonNullable<Saved["run"]>, kind: Kind): Run => ({ ...saved, kind, log: saved.log.slice(), fixRuns: saved.fixRuns.slice() });

export const savedOf = async (host: Host, library: Library, id: number): Promise<Run | undefined> => {
	const run = (await host.load?.(id))?.run, kind = run === undefined ? undefined : savedKind(library, run);

	return run === undefined || kind === undefined ? undefined : revived(run, kind);
};

export const answerTo = async (host: Host, id: number, ask: NonNullable<Saved["ask"]>): Promise<Answer | undefined> => {
	const thread = await host.comments(id);
	let at = -1;

	thread.forEach((comment, index) => {
		if (comment.author !== "you" && comment.body.trim() === ask.text.trim()) at = index;
	});

	const reply = at < 0 ? undefined : thread.slice(at + 1).find((comment) => comment.author === "you");

	if (reply === undefined) return undefined;

	return ask.choices.includes(reply.body) ? { choice: reply.body } : { text: reply.body };
};

export const split = async (host: Host, { park, persist, wait }: Parting, id: number, run: Run): Promise<void> => {
	const todo = await host.todo(id);
	const listed = partsOf(await Promise.all(todo.refs.map((ref) => host.pad(ref))));

	if ("refused" in listed || host.parts === undefined) {
		return park(id, run, "stuck", `The plan's parts cannot be filed: ${"refused" in listed ? listed.refused : "this host files no Todos"}. Run again to plan anew, or stop?`, ["Run again", "Stop"], undefined, "the plan's parts cannot be filed");
	}

	const kind = declaredKind(`${todo.title}\n${todo.body}`);
	const parts = run.parts ?? [];

	run.parts = parts;

	const base = await host.base?.();

	if (run.splitAt === undefined && base !== undefined) run.splitAt = await host.head?.(base);

	await fileParts(host, parts, listed.parts.map((part) => (kind === undefined || KIND_LINE.test(part.body) ? part : { ...part, body: `${part.body}\n\nKind: ${kind}` })), () => persist(id));

	for (const part of parts) await host.parts.own(part.id);

	await host.parts.block(id, parts.map((part) => part.id));

	const next = nextStep(run.kind, run.state, "done", reads(run));

	if (next !== undefined) run.state = next;

	return wait(id, run);
};

export const commitStep = async (host: Host, { branchOf, stick }: Committing, id: number, run: Run): Promise<boolean> => {
	let said = "";

	for (let tries = 0; tries < COMMIT_TRIES; tries += 1) {
		try {
			await host.commit?.(branchOf(id, run), `#${id} ${(await host.todo(id)).title}`);

			return true;
		} catch (error) {
			said = error instanceof Error ? error.message : String(error);
		}
	}

	await stick(id, run, `commit failed: ${brief(said)}`);

	return false;
};

export const clearOf = (kind: Kind): Pick<Run, "clear" | "skipped"> => ({ clear: true, skipped: Object.keys(kind.machine.states).filter((state) => talksAt(kind, state)) });

export const partsLine = (run: Run, prOf: (id: number) => number | undefined): string =>
	(run.parts ?? []).map((part) => `- #${part.id} ${part.title}${prOf(part.id) === undefined ? "" : ` (PR #${prOf(part.id)})`}${part.answer === undefined ? "" : ", went on without it"}`).join("\n");

type Spawning = { readonly id: number; readonly run: Run; readonly role: string; readonly answer: string | undefined; readonly name: string; readonly group: StepSpawn["group"]; readonly branch: string; readonly parts?: string };

export const spawnOf = (prompt: string, choice: Choice, { id, run, role, answer, name, group, branch, parts }: Spawning): StepSpawn => {
	const failure = (role === "fix" || (isTyped(run.kind) && role !== "review")) && run.failure !== undefined ? `\n\n## The failing check's output\n${run.failure}` : "";
	const joined = role === "fix" && parts !== undefined && parts !== "" ? `\n\n## The parts checked together\n${parts}` : "";
	const params: StepSpawn = { prompt: `${prompt}${failure}${joined}${answer === undefined ? "" : `\n\n## The user's answer\n${answer}`}`, name, todo: id, worktree: { branch } };

	if (group !== undefined) Object.assign(params, { group });

	if (choice.engine !== undefined) params.engine = choice.engine;

	if (choice.model !== undefined) params.model = choice.model;

	return params;
};

export const joined = async (host: Host, { branchOf, moveOn }: { readonly branchOf: (id: number) => string; readonly moveOn: (id: number, run: Run, to: string | undefined) => Promise<void> }, id: number, run: Run): Promise<void> => {
	const base = await host.base?.();

	if (base !== undefined && host.bring !== undefined) {
		const { conflicts } = await host.bring(run.branch ?? branchOf(id), base);

		if (conflicts.length > 0) {
			const fix = Object.entries(run.kind.machine.states).find(([, node]) => node.invoke?.src === "fix")?.[0] ?? (isTyped(run.kind) ? Object.entries(run.kind.machine.states).find(([, node]) => node.invoke?.src === "build")?.[0] : undefined);

			run.failure = `git stopped bringing ${base} into the branch; these files conflict: ${conflicts.join(", ")}. A merge is in progress in this Worktree: settle each conflict so the change still does its work on ${base}, and finish the merge.`;
			run.own = true;

			return moveOn(id, run, fix ?? run.kind.machine.initial);
		}
	}

	return moveOn(id, run, nextStep(run.kind, run.state, "done", reads(run)));
};
