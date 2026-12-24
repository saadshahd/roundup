import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import type { MenuItem } from "../../../packages/contracts/generated/extension_board/MenuItem";
import { clip } from "./clip.ts";
import type { Ticket } from "./rest.ts";

export type Live = { readonly id: string; readonly name: string; readonly state: string; readonly branch: string };

const MAX_LIST = 30;

const SEND_COST = 4;

const words = (text: string, count: number): string => text.split(/\s+/).filter((word) => word !== "").slice(0, count).join(" ");

const slugOf = (text: string): string =>
	text
		.toLowerCase()
		.replace(/[^a-z0-9]+/g, "-")
		.replace(/^-+|-+$/g, "")
		.slice(0, 40)
		.replace(/-+$/, "");

export const nameOf = (ticket: Ticket): string => `${ticket.key} ${words(ticket.summary, 4)}`.trim();

export const branchOf = (ticket: Ticket): string => `${ticket.key.toLowerCase()}-${slugOf(ticket.summary)}`.replace(/-+$/, "");

export const startPrompt = (ticket: Ticket): string => `Deliver Jira ticket ${ticket.key}: ${ticket.summary}\n${ticket.url}\n\nRead it with rup jira view --key ${ticket.key} and do the work. When it is done, move it with rup jira move --key ${ticket.key} --status <status>.`;

export const sendMessage = (ticket: Ticket): string => `About Jira ticket ${ticket.key}: ${ticket.summary}\n${ticket.url}`;

const field = (elements: Panel["elements"], id: string, label: string, name: string, value: string): string => {
	elements[id] = { kind: "input", label, name, value };

	return id;
};

export const menuOf = (elements: Panel["elements"], ticket: Ticket, statuses: readonly string[], agents: readonly Live[], backlog: boolean, cap: number): MenuItem[] => {
	const key = ticket.key;
	const start = `start-${key}`;

	elements[start] = {
		kind: "sheet",
		title: `Start an Agent for ${key}`,
		fields: [field(elements, `${start}-name`, "Name", "name", clip(nameOf(ticket))), field(elements, `${start}-branch`, "Branch", "branch", branchOf(ticket)), field(elements, `${start}-prompt`, "First prompt", "prompt", startPrompt(ticket))],
		send: { label: "Start", action: { name: "jira.start", args: { key } } },
	};

	const sends = agents.slice(0, MAX_LIST).flatMap((agent): MenuItem[] => {
		if (Object.keys(elements).length + SEND_COST > cap) return [];

		const sheet = `send-${key}-${agent.id}`;

		elements[sheet] = {
			kind: "sheet",
			title: clip(`Send ${key} to ${agent.name}`),
			fields: [field(elements, `${sheet}-agent`, "Agent", "agent", clip(agent.name)), field(elements, `${sheet}-branch`, "Branch", "branch", clip(agent.branch)), field(elements, `${sheet}-message`, "Message", "message", sendMessage(ticket))],
			send: { label: "Send", action: { name: "jira.send", args: { key, agent: agent.id } } },
		};

		return [{ kind: "action", id: `m-${key}-send-${agent.id}`, label: clip(`${agent.name} · ${agent.state}`), action: { name: "jira.sheet", args: { key }, sheet } }];
	});

	const moves = statuses
		.filter((status) => status !== ticket.status)
		.slice(0, MAX_LIST)
		.map((status, index): MenuItem => ({ kind: "action", id: `m-${key}-move-${index}`, label: clip(status), action: { name: "jira.move", args: { key, status } } }));

	const items: MenuItem[] = [
		{ kind: "action", id: `m-${key}-start`, label: "Start an Agent to deliver", action: { name: "jira.sheet", args: { key }, sheet: start } },
		{ kind: "submenu", label: "Send to an Agent", items: sends },
		{ kind: "submenu", label: "Move to", items: moves },
	];

	if (backlog) items.push({ kind: "action", id: `m-${key}-add`, label: "Add to sprint", action: { name: "jira.add", args: { keys: [key] } } });

	items.push({ kind: "action", id: `m-${key}-open`, label: "Open in Jira", action: { name: "jira.open", args: { key } } });

	return items;
};
