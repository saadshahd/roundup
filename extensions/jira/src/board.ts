import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import type { Filter } from "./model.ts";
import { type Linked, panelOf } from "./panel.ts";
import { type Exec, type Read, readJira } from "./twg.ts";

const EVERY_MS = 60_000;

export type Agent = { readonly id: string; readonly name: string; readonly state: string };

export type Host = {
	readonly exec: Exec;
	readonly show: (panel: Panel) => Promise<void>;
	readonly agents: () => Promise<readonly Agent[]>;
	readonly filter: () => Promise<Filter | null>;
	readonly setFilter: (filter: Filter) => Promise<void>;
	readonly links: () => Promise<Readonly<Record<string, string>>>;
	readonly setLinks: (links: Readonly<Record<string, string>>) => Promise<void>;
};

export const createBoard = (host: Host) => {
	let selected = false;
	let timer: ReturnType<typeof setInterval> | undefined;
	let last: Read | undefined;
	let filter: Filter | undefined;
	let reading = false;
	let again = false;
	const ticked = new Set<string>();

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

		await host.show(panelOf({ read: last, filter: await filterOf(), linked: await linked(), ticked }));
	};

	const refresh = async (): Promise<void> => {
		if (!selected) return;

		if (reading) {
			again = true;

			return;
		}

		reading = true;

		try {
			do {
				again = false;

				const read = await readJira(host.exec);

				if (!selected) return;

				if (read.ok) {
					last = read.value;
					await draw();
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
			await refresh();
		},
		filter: async (next: Filter): Promise<void> => {
			filter = next;
			await host.setFilter(next);
			await draw();
		},
		tick: async (key: string): Promise<void> => {
			if (!ticked.delete(key)) ticked.add(key);

			await draw();
		},
	};
};
