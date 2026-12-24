import type { Element } from "../../../packages/contracts/generated/extension/Element";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { clip } from "./clip.ts";
import type { Peek } from "../../../packages/contracts/generated/extension_board/Peek";
import type { Slot } from "../../../packages/contracts/generated/extension_board/Slot";
import { LANES, laneOf, STAGES } from "./lane.ts";
import { type Filter, pointsUsed, type Shown, shows } from "./model.ts";
import { agentTone, type Live, menuOf, type Offered, type Status } from "./menu.ts";
import { pullName, pullPrompt } from "./pull-prompt.ts";
import type { Access, Failure, Read, Sprint, Ticket } from "./rest.ts";

export type Linked = { readonly name: string; readonly state: string };

export type View =
	| { readonly failure: Failure }
	| { readonly read: Read; readonly part: Shown; readonly filter: Filter; readonly linked: Readonly<Record<string, Linked>>; readonly ticked: ReadonlySet<string>; readonly agents?: readonly Live[]; notice?: string };

const MAX_ELEMENTS = 500;

const CARD_COST = 5;

const ROOM = 4;

const SETTING = { site: "site", email: "email", projectKey: "project key", apiToken: "API token" } as const satisfies Record<keyof Access, string>;

export const lineOf = (failure: Failure): string => {
	switch (failure.kind) {
		case "unset":
			return `Add to Jira's Settings: ${failure.missing.map((name) => SETTING[name]).join(", ")}.`;
		case "signed-out":
			return "Jira refused the email or API token: check both in Jira's Settings.";
		case "forbidden":
			return `Your Jira account may not read this: ${failure.line}`;
		case "unreachable":
			return `Jira could not be reached at ${failure.line}`;
		case "untrusted":
			return `This Mac does not trust the certificate of ${failure.line}`;
		case "failed":
			return `Jira could not be read: ${failure.line}`;
	}
};

const STATES = new Map([["working", "Agent working"], ["waiting", "Agent waits on you"], ["idle", "Agent idle"]]);

const agentSlot = (linked: Linked | undefined): Slot => ({ text: linked === undefined ? "" : clip(`▸ ${linked.name}`) });

const pointsSlot = (ticket: Ticket): Slot => ({ text: ticket.points === null ? "" : `${ticket.points}`, look: { kind: "pill" } });

const personSlot = (ticket: Ticket, owner: string): Slot => ({ text: clip(ticket.assignee?.name ?? ""), look: { kind: "person", own: ticket.assignee?.id === owner } });

const dotSlot = (linked: Linked | undefined): Slot => ({ text: linked === undefined ? "" : (STATES.get(linked.state) ?? clip(`Agent ${linked.state}`)), look: { kind: "dot", tone: agentTone(linked?.state ?? "") } });

const peekOf = (ticket: Ticket, linked: Linked | undefined, owner: string): Peek => ({
	id: ticket.key,
	facts: [
		{ label: "Status", value: clip(ticket.status) },
		{ label: "Assignee", value: ticket.assignee === null ? "Unassigned" : ticket.assignee.id === owner ? "You" : clip(ticket.assignee.name) },
		{ label: "Priority", value: clip(ticket.priority ?? "none") },
		{ label: "Points", value: ticket.points === null ? "none" : `${ticket.points}` },
		{ label: "Agent", value: clip(linked?.name ?? "none") },
	],
});

type Drawing = { readonly elements: Panel["elements"]; readonly owner: string; readonly linked: Readonly<Record<string, Linked>>; readonly offered: Offered };

const card = ({ elements, owner, linked, offered }: Drawing, ticket: Ticket, cap: number): string => {
	const id = `card-${ticket.key}`;
	const agent = linked[ticket.key];

	elements[id] = {
		kind: "card",
		title: clip(ticket.summary),
		slots: [{ text: clip(ticket.status), look: { kind: "stage", stage: STAGES[laneOf(ticket)] } }, { text: ticket.key, look: { kind: "id" } }, agentSlot(agent), pointsSlot(ticket), personSlot(ticket, owner), dotSlot(agent)],
		peek: peekOf(ticket, agent, owner),
		menu: menuOf(elements, ticket, offered, false, cap),
	};

	return id;
};

const row = ({ elements, owner, linked, offered }: Drawing, ticket: Ticket, ticked: boolean, cap: number): string => {
	const id = `row-${ticket.key}`;
	const agent = linked[ticket.key];

	elements[id] = {
		kind: "list-row",
		title: clip(ticket.summary),
		id: ticket.key,
		slots: [agentSlot(agent), pointsSlot(ticket), personSlot(ticket, owner), dotSlot(agent)],
		tick: { on: ticked, action: { name: "jira.tick", args: { key: ticket.key } } },
		peek: peekOf(ticket, agent, owner),
		menu: menuOf(elements, ticket, offered, true, cap),
	};

	return id;
};

const one = (text: string): Panel => ({ root: "root", elements: { root: { kind: "stack", children: ["line"] }, line: { kind: "text", text: clip(text) } } });

export const READING = one("Reading Jira…");

const statusesOf = (read: Read): Status[] => {
	const found = new Map([...(read.sprint?.tickets ?? []), ...read.backlog].map((ticket) => [ticket.status, laneOf(ticket)]));

	return [...LANES.map((lane) => lane.id), "done" as const].flatMap((lane) => [...found].flatMap(([name, at]) => (at === lane ? [{ name, stage: STAGES[lane] }] : [])));
};

const drawBoard = (drawing: Drawing, sprint: Sprint, filter: Filter): string[] => {
	const { elements, owner } = drawing;
	const live = sprint.tickets.filter((ticket) => laneOf(ticket) !== "done");
	const shown = live.filter((ticket) => shows(ticket, owner, filter));
	const aside = [{ count: sprint.tickets.length - live.length, label: "done" }];

	if (filter === "mine") aside.push({ count: live.length - shown.length, label: "teammates' tickets" });

	let drawn = 0;

	const columns = LANES.map(({ id, title }) => ({
		id,
		title,
		stage: STAGES[id],
		cards: shown
			.filter((ticket) => laneOf(ticket) === id)
			.map((ticket) => {
				drawn += 1;

				return card(drawing, ticket, MAX_ELEMENTS - ROOM - (shown.length - drawn) * CARD_COST);
			}),
	}));

	elements.board = { kind: "columns", columns, aside, drop: { name: "jira.drop", args: {} } };

	return ["board"];
};

const drawBacklog = (drawing: Drawing, read: Read, ticked: ReadonlySet<string>): string[] => {
	const { elements } = drawing;
	const { sprint, backlog } = read;
	const end: string[] = [];

	if (sprint !== null && ticked.size > 0) {
		elements["add-ticked"] = { kind: "button", label: clip(`Add selected to ${sprint.name}`), icon: "arrow-up-to-line", key: "S", action: { name: "jira.add", args: { keys: [...ticked] } } };
		end.push("add-ticked");
	}

	if (sprint !== null && backlog.length > 0) {
		elements["pull-name"] = { kind: "input", label: "Agent", name: "name", value: pullName };
		elements["pull-prompt"] = { kind: "input", label: "Prompt", name: "prompt", value: pullPrompt(read) };
		elements.pull = { kind: "sheet", title: clip(`Ask an Agent to pull tickets into ${sprint.name}`), fields: ["pull-name", "pull-prompt"], send: { label: "Send", action: { name: "jira.pull-start", args: {} } } };
		elements["pull-ask"] = { kind: "button", label: "Ask an Agent to pull tickets into the sprint", icon: "sparkles", key: "P", action: { name: "jira.sheet", args: {}, sheet: "pull" } };
		end.push("pull-ask");
	}

	const head: Extract<Element, { kind: "header" }> = { kind: "header", title: "Backlog", count: backlog.length, end };

	if (sprint !== null) head.note = clip(`· ${pointsUsed(sprint.tickets)} points in ${sprint.name}`);

	elements["backlog-head"] = head;

	const children: string[] = [];

	for (const ticket of backlog) {
		if (Object.keys(elements).length + CARD_COST > MAX_ELEMENTS - ROOM) break;

		children.push(row(drawing, ticket, ticked.has(ticket.key), MAX_ELEMENTS - ROOM));
	}

	elements.backlog = { kind: "list", label: "Backlog", children };

	if (children.length === backlog.length) return ["backlog-head", "backlog"];

	elements["backlog-more"] = { kind: "text", text: `${backlog.length - children.length} more in Jira` };

	return ["backlog-head", "backlog", "backlog-more"];
};

const HINTS: Extract<Element, { kind: "key-hints" }>["hints"] = [
	{ keys: ["B", "L"], label: "board / backlog" },
	{ keys: ["F"], label: "filter" },
	{ keys: ["↑↓←→"], label: "move" },
	{ keys: ["Space"], label: "peek" },
	{ keys: ["↵"], label: "start an Agent" },
	{ keys: ["M"], label: "or right-click: menu" },
	{ keys: ["X"], label: "select (backlog)" },
	{ keys: ["Esc"], label: "close" },
];

export const panelOf = (view: View): Panel => {
	if ("failure" in view) return one(lineOf(view.failure));

	const { read, filter, linked, ticked } = view;
	const { sprint } = read;
	const part = sprint === null ? "backlog" : view.part;
	const elements: Panel["elements"] = {};
	const head: Extract<Element, { kind: "header" }> = { kind: "header", mark: "J", title: clip(sprint?.name ?? "No active sprint"), start: [], end: [] };
	const children = ["head"];

	elements.head = head;

	if (sprint !== null) {
		head.note = `ends ${sprint.end} · ${pointsUsed(sprint.tickets)} points`;
		elements.part = { kind: "segments", label: "View", value: `part-${part}`, segments: [{ id: "part-board", label: "Board", key: "B", action: { name: "jira.show", args: { part: "board" } } }, { id: "part-backlog", label: "Backlog", key: "L", action: { name: "jira.show", args: { part: "backlog" } } }] };
		head.start = ["part"];
	}

	if (part === "board") {
		elements.filter = { kind: "segments", label: "Filter", value: `filter-${filter}`, key: "F", segments: [{ id: "filter-mine", label: "Mine + unassigned", action: { name: "jira.filter", args: { filter: "mine" } } }, { id: "filter-all", label: "All sprint", action: { name: "jira.filter", args: { filter: "all" } } }] };
		head.end = ["filter"];
	}

	elements.refresh = { kind: "button", label: "Refresh from Jira", icon: "refresh-cw", key: "R", action: { name: "jira.refresh", args: {} } };
	head.end = [...(head.end ?? []), "refresh"];

	if (view.notice !== undefined) {
		elements.notice = { kind: "text", text: clip(view.notice) };
		children.push("notice");
	}

	const drawing: Drawing = { elements, owner: read.owner, linked, offered: { statuses: statusesOf(read), agents: view.agents ?? [], sprint: sprint?.name ?? null } };

	children.push(...(part === "board" && sprint !== null ? drawBoard(drawing, sprint, filter) : drawBacklog(drawing, read, ticked)), "keys");
	elements.keys = { kind: "key-hints", hints: sprint === null ? HINTS.slice(2) : HINTS };
	elements.root = { kind: "stack", children };

	return { root: "root", elements };
};
