import type { Host, StepSpawn } from "./host.ts";
import { declaredKind, KIND_LINE, nextStep, talksAt } from "./machine.ts";
import { partsOf } from "./split.ts";
import { reads, type Choice } from "./steps.ts";
import { brief } from "./rows.ts";
import type { Kind } from "./schema.ts";
import type { Run, Saved } from "./saved.ts";

type Answer = { readonly text?: string; readonly choice?: string };

type Parting = {
	readonly park: (id: number, run: Run, held: "stuck" | "cap", text: string, choices: readonly string[], cap?: undefined, why?: string) => Promise<void>;
	readonly advance: (id: number, run: Run, to: string | undefined) => Promise<void>;
};

type Committing = {
	readonly branchOf: (id: number, run: Run) => string;
	readonly stick: (id: number, run: Run, why: string) => Promise<void>;
};

const COMMIT_TRIES = 3;

export const revived = (saved: NonNullable<Saved["run"]>, kind: Kind): Run => ({ ...saved, kind, log: saved.log.slice(), fixRuns: saved.fixRuns.slice() });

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

export const split = async (host: Host, { park, advance }: Parting, id: number, run: Run): Promise<void> => {
	const todo = await host.todo(id);
	const listed = partsOf(await Promise.all(todo.refs.map((ref) => host.pad(ref))));

	if ("refused" in listed || host.parts === undefined) {
		return park(id, run, "stuck", `The plan's parts cannot be filed: ${"refused" in listed ? listed.refused : "this host files no Todos"}. Run again to plan anew, or stop?`, ["Run again", "Stop"], undefined, "the plan's parts cannot be filed");
	}

	const kind = declaredKind(`${todo.title}\n${todo.body}`);
	const made: number[] = [];

	for (const part of listed.parts) {
		const body = kind === undefined || KIND_LINE.test(part.body) ? part.body : `${part.body}\n\nKind: ${kind}`;

		made.push(await host.parts.create({ title: part.title, body, blockers: part.waitsOn.map((place) => made[place - 1] ?? 0) }));
	}

	for (const part of made) await host.parts.own(part);

	return advance(id, run, nextStep(run.kind, run.state, "done", reads(run)));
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

type Spawning = { readonly id: number; readonly run: Run; readonly role: string; readonly answer: string | undefined; readonly name: string; readonly group: StepSpawn["group"]; readonly branch: string };

export const spawnOf = (prompt: string, choice: Choice, { id, run, role, answer, name, group, branch }: Spawning): StepSpawn => {
	const failure = role === "fix" && run.failure !== undefined ? `\n\n## The failing check's output\n${run.failure}` : "";
	const params: StepSpawn = { prompt: `${prompt}${failure}${answer === undefined ? "" : `\n\n## The user's answer\n${answer}`}`, name, todo: id, worktree: { branch } };

	if (group !== undefined) Object.assign(params, { group });

	if (choice.engine !== undefined) params.engine = choice.engine;

	if (choice.model !== undefined) params.model = choice.model;

	return params;
};
