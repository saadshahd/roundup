import type { Element } from "../../../packages/contracts/generated/extension/Element";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { type Filter, laneOf, type Lane, pointsUsed, shows } from "./model.ts";
import { type Live, menuOf } from "./menu.ts";
import { pullName, pullPrompt } from "./pull-prompt.ts";
import type { Access, Failure, Read, Ticket } from "./rest.ts";

export type Linked = { readonly name: string; readonly state: string };

export type View =
	| { readonly failure: Failure }
	| { readonly read: Read; readonly filter: Filter; readonly linked: Readonly<Record<string, Linked>>; readonly ticked: ReadonlySet<string>; readonly agents?: readonly Live[]; notice?: string };

const COLUMNS: readonly { readonly id: Lane; readonly title: string }[] = [
	{ id: "todo", title: "To do" },
	{ id: "progress", title: "In progress" },
	{ id: "review", title: "In review" },
];

const MAX_ELEMENTS = 500;

const MAX_TEXT = 200;

const CARD_COST = 6;

const BACKLOG_ROOM = 100;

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

const clip = (text: string): string => {
	const letters = [...text];

	return letters.length <= MAX_TEXT ? text : `${letters.slice(0, MAX_TEXT - 1).join("")}…`;
};

const toneOf = (state: string): Extract<Element, { kind: "chip" }>["tone"] => (state === "waiting" ? "waiting" : state === "failed" ? "fault" : state === "done" ? "pass" : "neutral");

const dotOf = (elements: Panel["elements"], id: string, linked: Linked | undefined): string | null => {
	if (linked === undefined) return null;

	elements[id] = { kind: "chip", text: linked.state, tone: toneOf(linked.state) };

	return id;
};

const pointsText = (ticket: Ticket): string => (ticket.points === null ? "" : `${ticket.points}`);

const heading = (read: Read): string => {
	if (read.sprint === null) return "No active sprint";

	return `${read.sprint.name} · ends ${read.sprint.end} · ${pointsUsed(read.sprint.tickets)} pts`;
};

type Menus = { readonly statuses: readonly string[]; readonly agents: readonly Live[]; readonly sprinting: boolean };

const card = (elements: Panel["elements"], ticket: Ticket, linked: Linked | undefined, menus: Menus, cap: number): string => {
	const id = `card-${ticket.key}`;
	const dot = dotOf(elements, `${id}-dot`, linked);

	elements[id] = {
		kind: "card",
		title: clip(ticket.summary),
		slots: [{ text: ticket.status }, { text: ticket.key }, { text: linked?.name ?? "" }, { text: pointsText(ticket) }, { text: ticket.assignee?.name ?? "" }, dot === null ? { text: "" } : { chip: dot }],
		menu: menuOf(elements, ticket, menus.statuses, menus.agents, false, cap),
	};

	return id;
};

const row = (elements: Panel["elements"], ticket: Ticket, linked: Linked | undefined, ticked: boolean, menus: Menus, cap: number): string => {
	const id = `row-${ticket.key}`;
	const dot = dotOf(elements, `${id}-dot`, linked);
	const meta = [linked?.name ?? "", pointsText(ticket), ticket.assignee?.name ?? ""].join(" · ");

	elements[`${id}-meta`] = { kind: "text", text: meta };
	elements[`${id}-tick`] = { kind: "button", label: ticked ? "Ticked" : "Tick", action: { name: "jira.tick", args: { key: ticket.key } } };
	const made: Extract<Element, { kind: "wait-row" }> = { kind: "wait-row", icon: "clock", title: clip(`${ticket.key} ${ticket.summary}`), children: [`${id}-meta`, `${id}-tick`], menu: menuOf(elements, ticket, menus.statuses, menus.agents, menus.sprinting, cap) };

	if (dot !== null) made.chip = dot;

	elements[id] = made;

	return id;
};

const one = (text: string): Panel => ({ root: "root", elements: { root: { kind: "stack", children: ["line"] }, line: { kind: "text", text: clip(text) } } });

export const panelOf = (view: View): Panel => {
	if ("failure" in view) return one(lineOf(view.failure));

	const { read, filter, linked, ticked } = view;
	const elements: Panel["elements"] = {};
	const children = ["head", "filter-mine", "filter-all"];
	const inSprint = read.sprint?.tickets ?? [];
	const menus: Menus = { statuses: [...new Set([...inSprint, ...read.backlog].map((ticket) => ticket.status))], agents: view.agents ?? [], sprinting: read.sprint !== null };
	const shown = inSprint.filter((ticket) => shows(ticket, read.owner, filter));
	const hidden = inSprint.length - shown.length;

	elements.head = { kind: "heading", text: heading(read) };
	elements["filter-mine"] = { kind: "button", label: "Mine + unassigned", action: { name: "jira.filter", args: { filter: "mine" } } };
	elements["filter-all"] = { kind: "button", label: "All", action: { name: "jira.filter", args: { filter: "all" } } };

	if (view.notice !== undefined) {
		elements.notice = { kind: "text", text: view.notice };
		children.push("notice");
	}

	if (ticked.size > 0 && menus.sprinting) {
		elements["add-ticked"] = { kind: "button", label: "Add to sprint", action: { name: "jira.add", args: { keys: [...ticked] } } };
		children.push("add-ticked");
	}

	if (hidden > 0) {
		elements.hidden = { kind: "text", text: `${hidden} hidden` };
		children.push("hidden");
	}

	let drawn = 0;

	const columns = COLUMNS.map((column) => ({
		id: column.id,
		title: column.title,
		cards: shown
			.filter((ticket) => laneOf(ticket) === column.id)
			.map((ticket) => {
				drawn += 1;

				return card(elements, ticket, linked[ticket.key], menus, MAX_ELEMENTS - BACKLOG_ROOM - (shown.length - drawn) * CARD_COST);
			}),
	}));

	elements.board = { kind: "columns", columns };
	children.push("board");

	const done = shown.filter((ticket) => laneOf(ticket) === "done").length;

	elements.done = { kind: "text", text: `${done} done` };
	elements["backlog-head"] = { kind: "heading", text: "Backlog" };
	children.push("done", "backlog-head");

	if (menus.sprinting && read.backlog.length > 0) {
		elements["pull-name"] = { kind: "input", label: "Name", name: "name", value: pullName };
		elements["pull-prompt"] = { kind: "input", label: "First prompt", name: "prompt", value: pullPrompt(read) };
		elements.pull = { kind: "sheet", title: "Ask an Agent to pull", fields: ["pull-name", "pull-prompt"], send: { label: "Start", action: { name: "jira.pull-start", args: {} } } };
		elements["pull-ask"] = { kind: "button", label: "Ask an Agent to pull", action: { name: "jira.sheet", args: {}, sheet: "pull" } };
		children.push("pull-ask");
	}

	let rows = 0;

	for (const ticket of read.backlog) {
		const before = { ...elements };

		children.push(row(elements, ticket, linked[ticket.key], ticked.has(ticket.key), menus, MAX_ELEMENTS - 2));

		if (Object.keys(elements).length > MAX_ELEMENTS - 2) {
			children.pop();

			for (const id of Object.keys(elements)) if (!(id in before)) delete elements[id];

			break;
		}

		rows += 1;
	}

	if (rows < read.backlog.length) {
		elements["backlog-more"] = { kind: "text", text: `${read.backlog.length - rows} more in Jira` };
		children.push("backlog-more");
	}

	elements.root = { kind: "stack", children };

	return { root: "root", elements };
};
