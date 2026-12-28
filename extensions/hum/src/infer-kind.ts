import type { Host, TodoText } from "./host.ts";
import { declaredKind } from "./machine.ts";
import type { Library, Run } from "./saved.ts";
import type { Kind } from "./schema.ts";
import { groupOf, wholeOf } from "./steps.ts";

type InferDeps = {
	readonly inferring: Map<string, number>;
	readonly kindAsked: Set<number>;
	readonly chosen: Map<number, Kind>;
	readonly queue: number[];
	readonly parked: Map<number, Run>;
	readonly runs: Map<number, Run>;
	readonly branchOf: (id: number) => string;
	readonly ask: (id: number, run: Run | undefined, text: string, choices: readonly string[]) => Promise<void>;
	readonly redraw: () => Promise<void>;
	readonly settle: () => Promise<void>;
};

export const createInfer = (host: Host, library: Library, { inferring, kindAsked, chosen, queue, parked, runs, branchOf, ask, redraw, settle }: InferDeps) => {
	const infer = async (id: number, todo: TodoText): Promise<void> => {
		const names = Object.keys(library.kinds);
		const prompt = `Pick the kind of work this Todo is. The kinds are: ${names.join(", ")}.\nAdd one line \`Kind: <name>\`, naming one of them, to the end of the Todo's body with \`rup todo update\`, then stop. Change nothing else.\n\n# ${todo.title}\n${todo.body}`;
		const agent = await host.spawn({ prompt, name: `#${id} Kind`, group: groupOf(todo, wholeOf(id, parked, runs)), todo: id, worktree: { branch: branchOf(id) } });

		inferring.set(agent.id, id);
		await redraw();
	};

	const inferred = async (agent: string): Promise<boolean> => {
		const id = inferring.get(agent);

		if (id === undefined) return false;

		inferring.delete(agent);
		const todo = await host.todo(id);
		const named = declaredKind(`${todo.title}\n${todo.body}`);
		const kind = named === undefined ? undefined : library.kinds[named];

		if (kind === undefined) {
			kindAsked.add(id);
			await ask(id, undefined, "Which kind of work is this?", Object.keys(library.kinds));

			return true;
		}

		chosen.set(id, kind);
		queue.push(id);
		await settle();

		return true;
	};

	return { infer, inferred };
};
