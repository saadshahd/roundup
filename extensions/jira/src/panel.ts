import type { Element } from "../../../packages/contracts/generated/extension/Element";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { type Filter, laneOf, type Lane, pointsUsed, shows } from "./model.ts";
import { type Live, menuOf } from "./menu.ts";
import type { Failure, Read, Ticket } from "./twg.ts";

export type Linked = { readonly name: string; readonly state: string };

export type View =
	| { readonly failure: Failure }
	| { readonly read: Read; readonly filter: Filter; readonly linked: Readonly<Record<string, Linked>>; readonly ticked: ReadonlySet<string>; readonly agents?: readonly Live[]; notice?: string };

const COLUMNS: readonly { readonly id: Lane; readonly title: string }[] = [
	{ id: "todo", title: "To do" },
	{ id: "progress", title: "In progress" },
	{ id: "review", title: "In review" },
];

const LINE = {
	missing: "twg is not installed: install the Teamwork Graph CLI and run `twg login`.",
	"signed-out": "twg is signed out: run `twg login`.",
} as const;

export const lineOf = (failure: Failure): string => (failure.kind === "failed" ? `Jira could not be read: ${failure.line}` : LINE[failure.kind]);

const toneOf = (state: string): Extract<Element, { kind: "chip" }>["tone"] => (state === "waiting" ? "waiting" : state === "failed" ? "fault" : state === "done" ? "pass" : "neutral");

const dotOf = (elements: Panel["elements"], id: string, linked: Linked | undefined): string | null => {
	if (linked === undefined) return null;

	elements[id] = { kind: "chip", text: linked.state, tone: toneOf(linked.state) };

	return id;
};

const pointsText = (ticket: Ticket): string => (ticket.points === null ? "" : `${ticket.points}`);

const heading = (read: Read): string => {
	const used = pointsUsed(read.sprint.tickets);
	const points = read.sprint.capacity === null ? `${used} pts` : `${used}/${read.sprint.capacity} pts`;

	return `${read.sprint.name} · ends ${read.sprint.end} · ${points}`;
};

type Menus = { readonly statuses: readonly string[]; readonly agents: readonly Live[] };

const card = (elements: Panel["elements"], ticket: Ticket, linked: Linked | undefined, menus: Menus): string => {
	const id = `card-${ticket.key}`;
	const dot = dotOf(elements, `${id}-dot`, linked);

	elements[id] = {
		kind: "card",
		title: ticket.summary,
		slots: [{ text: ticket.status }, { text: ticket.key }, { text: linked?.name ?? "" }, { text: pointsText(ticket) }, { text: ticket.assignee ?? "" }, dot === null ? { text: "" } : { chip: dot }],
		menu: menuOf(elements, ticket, menus.statuses, menus.agents, false),
	};

	return id;
};

const row = (elements: Panel["elements"], ticket: Ticket, linked: Linked | undefined, ticked: boolean, menus: Menus): string => {
	const id = `row-${ticket.key}`;
	const dot = dotOf(elements, `${id}-dot`, linked);
	const meta = [linked?.name ?? "", pointsText(ticket), ticket.assignee ?? ""].join(" · ");

	elements[`${id}-meta`] = { kind: "text", text: meta };
	elements[`${id}-tick`] = { kind: "button", label: ticked ? "Ticked" : "Tick", action: { name: "jira.tick", args: { key: ticket.key } } };
	const made: Extract<Element, { kind: "wait-row" }> = { kind: "wait-row", icon: "clock", title: `${ticket.key} ${ticket.summary}`, children: [`${id}-meta`, `${id}-tick`], menu: menuOf(elements, ticket, menus.statuses, menus.agents, true) };

	if (dot !== null) made.chip = dot;

	elements[id] = made;

	return id;
};

const one = (text: string): Panel => ({ root: "root", elements: { root: { kind: "stack", children: ["line"] }, line: { kind: "text", text } } });

export const panelOf = (view: View): Panel => {
	if ("failure" in view) return one(lineOf(view.failure));

	const { read, filter, linked, ticked } = view;
	const elements: Panel["elements"] = {};
	const children = ["head", "filter-mine", "filter-all"];
	const menus: Menus = { statuses: [...new Set([...read.sprint.tickets, ...read.backlog].map((ticket) => ticket.status))], agents: view.agents ?? [] };
	const shown = read.sprint.tickets.filter((ticket) => shows(ticket, read.owner, filter));
	const hidden = read.sprint.tickets.length - shown.length;

	elements.head = { kind: "heading", text: heading(read) };
	elements["filter-mine"] = { kind: "button", label: "Mine + unassigned", action: { name: "jira.filter", args: { filter: "mine" } } };
	elements["filter-all"] = { kind: "button", label: "All", action: { name: "jira.filter", args: { filter: "all" } } };

	if (view.notice !== undefined) {
		elements.notice = { kind: "text", text: view.notice };
		children.push("notice");
	}

	if (ticked.size > 0) {
		elements["add-ticked"] = { kind: "button", label: "Add to sprint", action: { name: "jira.add", args: { keys: [...ticked] } } };
		children.push("add-ticked");
	}

	if (hidden > 0) {
		elements.hidden = { kind: "text", text: `${hidden} hidden` };
		children.push("hidden");
	}

	elements.board = {
		kind: "columns",
		columns: COLUMNS.map((column) => ({ id: column.id, title: column.title, cards: shown.filter((ticket) => laneOf(ticket) === column.id).map((ticket) => card(elements, ticket, linked[ticket.key], menus)) })),
	};
	children.push("board");

	const done = shown.filter((ticket) => laneOf(ticket) === "done").length;

	elements.done = { kind: "text", text: `${done} done` };
	elements["backlog-head"] = { kind: "heading", text: "Backlog" };
	children.push("done", "backlog-head");

	for (const ticket of read.backlog) children.push(row(elements, ticket, linked[ticket.key], ticked.has(ticket.key), menus));

	elements.root = { kind: "stack", children };

	return { root: "root", elements };
};
