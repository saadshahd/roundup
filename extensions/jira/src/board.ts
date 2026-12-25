import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { LANES, laneOf } from "./lane.ts";
import type { Filter, Shown } from "./model.ts";
import { branchOf, nameOf, sendMessage, startPrompt } from "./menu.ts";
import { pullName, pullPrompt } from "./pull-prompt.ts";
import { type Linked, lineOf, panelOf, READING, type View } from "./panel.ts";
import type { Jira, Read, Reply, Ticket } from "./rest.ts";

const EVERY_MS = 60_000;

export type Agent = { readonly id: string; readonly name: string; readonly state: string; readonly branch?: string };

export type Edited = Readonly<Record<string, string>>;

export type Host = {
	readonly jira: Jira;
	readonly show: (panel: Panel) => Promise<void>;
	readonly agents: () => Promise<readonly Agent[]>;
	readonly filter: () => Promise<Filter | null>;
	readonly setFilter: (filter: Filter) => Promise<void>;
	readonly links: () => Promise<Readonly<Record<string, string>>>;
	readonly setLinks: (links: Readonly<Record<string, string>>) => Promise<void>;
	readonly spawn: (params: { readonly name: string; readonly branch: string; readonly prompt: string }) => Promise<{ readonly id: string }>;
	readonly send: (agent: string, body: string) => Promise<void>;
	readonly pull: (params: { readonly name: string; readonly prompt: string }) => Promise<{ readonly id: string }>;
	readonly passed: (agent: string) => Promise<boolean>;
	readonly reviewed: () => Promise<Readonly<Record<string, string>>>;
	readonly setReviewed: (reviewed: Readonly<Record<string, string>>) => Promise<void>;
	readonly open: (url: string) => Promise<void>;
};

const text = (inputs: Edited, name: string, fallback: string): string => {
	return inputs[name] ?? fallback;
};

export const createBoard = (host: Host) => {
	let selected = false;
	let timer: ReturnType<typeof setInterval> | undefined;
	let last: Read | undefined;
	let filter: Filter | undefined;
	let part: Shown = "board";
	let reading = false;
	let again = false;
	const ticked = new Set<string>();
	let notice: string | undefined;

	const filterOf = async (): Promise<Filter> => (filter ??= (await host.filter()) ?? "mine");

	const linked = async (): Promise<Record<string, Linked>> => {
		const kept = await host.links();
		const agents = await host.agents();
		const alive = Object.entries(kept).filter(([, id]) => agents.some((agent) => agent.id === id));

		if (alive.length !== Object.keys(kept).length) await host.setLinks(Object.fromEntries(alive));

		return Object.fromEntries(alive.flatMap(([key, id]) => agents.filter((agent) => agent.id === id).map((agent): [string, Linked] => [key, { name: agent.name, state: agent.state }])));
	};

	const draw = async (): Promise<void> => {
		if (!selected || last === undefined) return;

		const agents = (await host.agents()).map((agent) => ({ ...agent, branch: agent.branch ?? "" }));

		const view: View = { read: last, part, filter: await filterOf(), linked: await linked(), ticked, agents };

		if (notice !== undefined) view.notice = notice;

		await host.show(panelOf(view));
	};

	const ticketOf = (key: string): Ticket | undefined => [...(last?.sprint?.tickets ?? []), ...(last?.backlog ?? [])].find((ticket) => ticket.key === key);

	const inProgress = (): string => last?.sprint?.tickets.find((ticket) => ticket.category === "indeterminate" && laneOf(ticket) === "progress")?.status ?? "In Progress";

	const link = async (key: string, agent: string): Promise<void> => host.setLinks({ ...(await host.links()), [key]: agent });

	const changed = async (done: Promise<Reply<null>>): Promise<void> => {
		const reply = await done;

		notice = reply.ok ? undefined : lineOf(reply.failure);

		if (reply.ok) await refresh();
		else await draw();
	};

	const handed = async (ticket: Ticket, agent: string): Promise<void> => {
		await link(ticket.key, agent);

		if (ticket.category === "new") await changed(host.jira.move(ticket.key, inProgress()));
		else await draw();
	};

	const reviewStatus = (): string => [...(last?.sprint?.tickets ?? [])].find((ticket) => laneOf(ticket) === "review")?.status ?? "In review";

	const watch = async (): Promise<boolean> => {
		const kept = await host.links();
		const reviewed = { ...(await host.reviewed()) };
		let moved = false;

		for (const [key, agent] of Object.entries(kept)) {
			const ticket = ticketOf(key);

			if (ticket === undefined || reviewed[key] !== undefined || (ticket.category !== "new" && laneOf(ticket) !== "progress") || !(await host.passed(agent))) continue;

			if (!(await host.jira.move(key, reviewStatus())).ok) continue;

			reviewed[key] = agent;
			await host.setReviewed(reviewed);
			moved = true;
		}

		return moved;
	};

	const refresh = async (): Promise<Error | undefined> => {
		try {
			await read();
		} catch (error) {
			const failed = error instanceof Error ? error : new Error(String(error));

			if (selected) await host.show(panelOf({ failure: { kind: "failed", line: failed.message } })).catch(() => undefined);

			return failed;
		}
	};

	const read = async (): Promise<void> => {
		if (!selected) return;

		if (reading) {
			again = true;

			return;
		}

		reading = true;

		try {
			do {
				again = false;

				const read = await host.jira.read();

				if (!selected) return;

				if (read.ok) {
					last = read.value;

					if (await watch()) again = true;
					else await draw();
				} else await host.show(panelOf({ failure: read.failure }));
			} while (again);
		} finally {
			reading = false;
		}
	};

	return {
		select: async (on: boolean): Promise<void> => {
			if (on === selected) return;

			selected = on;

			if (!on) {
				clearInterval(timer);
				timer = undefined;

				return;
			}

			timer = setInterval(() => void refresh(), EVERY_MS);

			if (last === undefined) await host.show(READING).catch(() => undefined);

			const failed = await refresh();

			if (failed !== undefined) throw failed;
		},
		filter: async (next: Filter): Promise<void> => {
			filter = next;
			await host.setFilter(next);
			await draw();
		},
		show: async (next: Shown): Promise<void> => {
			part = next;
			await draw();
		},
		refresh: async (): Promise<void> => void (await refresh()),
		tick: async (key: string): Promise<void> => {
			if (!ticked.delete(key)) ticked.add(key);

			await draw();
		},
		move: async (key: string, status: string): Promise<void> => {
			if (ticketOf(key)?.status !== status) await changed(host.jira.move(key, status));
		},
		drop: async (card: string, column: string): Promise<void> => {
			const ticket = ticketOf(card.replace(/^card-/, ""));
			const lane = LANES.find((each) => each.id === column);

			if (ticket === undefined || lane === undefined || laneOf(ticket) === lane.id) return;

			await changed(host.jira.moveToLane(ticket.key, lane.id));
		},
		add: async (keys: readonly string[]): Promise<void> => {
			const reply = await host.jira.add(keys);

			if (!reply.ok) {
				notice = lineOf(reply.failure);
				await draw();

				return;
			}

			for (const key of keys) ticked.delete(key);

			notice = undefined;
			await refresh();
		},
		start: async (key: string, inputs: Edited): Promise<void> => {
			const ticket = ticketOf(key);

			if (ticket === undefined) return;

			const agent = await host.spawn({ name: text(inputs, "name", nameOf(ticket)), branch: text(inputs, "branch", branchOf(ticket)), prompt: text(inputs, "prompt", startPrompt(ticket)) });

			await handed(ticket, agent.id);
		},
		pull: async (inputs: Edited): Promise<void> => {
			if (last === undefined) return;

			await host.pull({ name: text(inputs, "name", pullName), prompt: text(inputs, "prompt", pullPrompt(last)) });
		},
		send: async (key: string, agent: string, inputs: Edited): Promise<void> => {
			const ticket = ticketOf(key);

			if (ticket === undefined) return;

			await host.send(agent, text(inputs, "message", sendMessage(ticket)));
			await handed(ticket, agent);
		},
		open: async (key: string): Promise<void> => {
			const ticket = ticketOf(key);

			if (ticket !== undefined) await host.open(ticket.url);
		},
	};
};
