import { lineOf } from "./panel.ts";
import type { Jira, Ticket } from "./rest.ts";

const YES = "Yes";

const NO = "No";

export type Todos = {
	readonly create: (title: string, body: string) => Promise<number>;
	readonly ask: (id: number, text: string, choices: readonly string[]) => Promise<void>;
	readonly finish: (id: number, note: string | null) => Promise<void>;
	readonly open: () => Promise<readonly number[]>;
};

export type Pulling = {
	readonly jira: Jira;
	readonly todos: Todos;
	readonly pending: () => Promise<Readonly<Record<string, string>>>;
	readonly setPending: (pending: Readonly<Record<string, string>>) => Promise<void>;
};

export type Said = { readonly done: true; readonly say?: string } | { readonly deny: string };

const pointsOf = (ticket: Ticket): string => (ticket.points === null ? "no points" : `${ticket.points} pts`);

const sayOf = (ticket: Ticket): string => `${ticket.key} (${pointsOf(ticket)})`;

export const createPulling = (host: Pulling) => ({
	ask: async (keys: readonly string[]): Promise<Said> => {
		if (keys.length === 0) return { deny: "Name the backlog tickets to pull, such as rup jira pull B-1 B-2" };

		const open = new Set(await host.todos.open());
		const pending = Object.fromEntries(Object.entries(await host.pending()).filter(([id]) => open.has(Number(id))));

		if (Object.keys(pending).length > 0) return { deny: "A pull question is already waiting for the owner" };

		const read = await host.jira.read();

		if (!read.ok) return { deny: lineOf(read.failure) };

		const chosen: Ticket[] = [];

		for (const key of keys) {
			const ticket = read.value.backlog.find((candidate) => candidate.key === key);

			if (ticket === undefined) return { deny: `${key} is not in the backlog` };

			chosen.push(ticket);
		}

		const sprint = read.value.sprint?.name;

		if (sprint === undefined) return { deny: "There is no active sprint to add to" };

		const list = chosen.map(sayOf).join(", ");
		const id = await host.todos.create(`Add ${chosen.length} ticket${chosen.length === 1 ? "" : "s"} to ${sprint}?`, list);

		await host.setPending({ [id]: chosen.map((ticket) => ticket.key).join(",") });
		await host.todos.ask(id, `Add ${list} to ${sprint}?`, [YES, NO]);

		return { done: true, say: `Asked the owner about ${list}; nothing is added until they answer yes.` };
	},
	answered: async (id: number, answer: string): Promise<void> => {
		const pending = await host.pending();
		const keys = pending[`${id}`];

		if (keys === undefined) return;

		await host.setPending(Object.fromEntries(Object.entries(pending).filter(([todo]) => todo !== `${id}`)));

		const added = answer === YES ? await host.jira.add(keys.split(",")) : null;

		await host.todos.finish(id, added !== null && !added.ok ? lineOf(added.failure) : null);
	},
});
