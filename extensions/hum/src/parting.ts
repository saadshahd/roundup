import type { Host } from "./host.ts";
import { causeOf, questionOf, unansweredEnd, type Ends } from "./parts.ts";
import type { PartRecord, Run } from "./saved.ts";
import type { Part } from "./split.ts";
import type { Wait } from "./panel.ts";

export const fileParts = async (host: Host, parts: PartRecord[], listed: readonly Part[], saved: () => Promise<void>): Promise<void> => {
	const create = host.parts?.create;

	if (create === undefined) return;

	for (const [at, part] of listed.entries()) {
		if (parts[at] !== undefined) continue;

		const blockers = part.waitsOn.map((place) => parts[place - 1]?.id ?? 0);
		const id = await create({ title: part.title, body: part.body, blockers });

		parts.push({ id, title: part.title, body: part.body, blockers });
		await saved();
	}
};

const replaceBlocker = async (host: Host, todos: readonly number[], old: number, now: number | undefined): Promise<void> => {
	for (const todo of todos) {
		const { blockers = [] } = await host.todo(todo);

		if (!blockers.includes(old)) continue;

		await host.parts?.block(todo, blockers.flatMap((blocker) => (blocker !== old ? [blocker] : now === undefined ? [] : [now])));
	}
};

type Holds = {
	readonly parked: Map<number, Run>;
	readonly continuing: Map<number, Run>;
	readonly queue: number[];
	readonly waiting: Set<number>;
	readonly open: ReadonlyMap<number, Wait>;
	readonly stopped: ReadonlySet<number>;
	readonly landed: ReadonlySet<number>;
	readonly unreviewed: ReadonlySet<number>;
	readonly branchOf: (id: number) => string;
	readonly persist: (id: number) => Promise<void>;
	readonly finish: (id: number) => Promise<void>;
	readonly release: () => Promise<void>;
	readonly settle: () => Promise<void>;
	readonly ask: (id: number, run: Run, text: string, choices: readonly string[]) => Promise<void>;
	readonly stop: (id: number) => Promise<void>;
	readonly halted: (id: number) => Promise<void>;
	readonly returned: (id: number) => Promise<void>;
};

export const createParting = (host: Host, at: Holds) => {
	const endsOf = async (): Promise<Ends> => ({ listed: (await host.parts?.list()) ?? new Map(), landed: at.landed, unreviewed: at.unreviewed, stopped: at.stopped });

	const wake = (id: number): void => {
		const run = at.parked.get(id);

		if (run?.parts !== undefined) at.continuing.set(id, run);

		at.queue.push(id);
	};

	const wait = async (id: number, run: Run): Promise<void> => {
		at.parked.set(id, run);
		at.waiting.add(id);
		await at.persist(id);
		await at.finish(id);
		await at.release();
		await at.settle();
	};

	const haltParts = async (run: Run | undefined): Promise<void> => {
		const ends = await endsOf();

		for (const part of run?.parts ?? []) if (part.answer === undefined && causeOf(part.id, ends) === undefined) await at.halted(part.id);
	};

	const partsCheck = async (): Promise<void> => {
		const asking = [...at.parked].filter(([id, run]) => run.parts !== undefined && at.waiting.has(id) && !at.open.has(id));

		if (asking.length === 0) return;

		const ends = await endsOf();

		for (const [id, run] of asking) {
			const found = unansweredEnd(run.parts ?? [], ends);

			if (found === undefined) continue;

			const onBase = ends.listed.has(found.part.id) && ((await host.unlanded?.(at.branchOf(found.part.id))) ?? ["?"]).length === 0;
			const { text, choices } = questionOf(found.part, found.cause, onBase);

			run.partAsk = found.part.id;
			await at.ask(id, run, text, choices);
		}
	};

	const partAnswered = async (id: number, run: Run, picked: string): Promise<void> => {
		const parts = run.parts ?? [];
		const part = parts.find((each) => each.id === run.partAsk);
		const todos = [id, ...parts.map((each) => each.id)];

		run.partAsk = undefined;
		await host.takeBack?.(id);

		if (picked === "Stop") {
			await haltParts(run);
			at.waiting.delete(id);

			return at.stop(id);
		}

		if (part !== undefined && picked.startsWith("Go on")) {
			part.answer = "without";
			await replaceBlocker(host, todos, part.id, undefined);
		}

		if (part !== undefined && picked === "Run it again") {
			const old = part.id;
			const made = at.stopped.has(old) ? undefined : await host.parts?.create({ title: part.title, body: part.body, blockers: part.blockers });

			if (made === undefined) await at.returned(old);
			else {
				await host.parts?.own(made);
				part.id = made;
				await replaceBlocker(host, todos, old, made);

				for (const each of parts) each.blockers = each.blockers.map((blocker) => (blocker === old ? made : blocker));
			}
		}

		await at.persist(id);
		await partsCheck();
		await at.release();
		await at.settle();
	};

	return { wake, wait, haltParts, partsCheck, partAnswered };
};
