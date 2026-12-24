import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import type { Icon } from "../../../packages/contracts/generated/extension/Icon";
import type { Tone } from "../../../packages/contracts/generated/extension/Tone";
import type { ItemMark } from "../../../packages/contracts/generated/extension_board/ItemMark";
import type { MenuItem } from "../../../packages/contracts/generated/extension_board/MenuItem";
import type { Stage } from "../../../packages/contracts/generated/extension_board/Stage";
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

export const nameOf = (ticket: Ticket): string => `${ticket.key} ${words(ticket.summary, 3)}`.trim();

export const branchOf = (ticket: Ticket): string => `${ticket.key.toLowerCase()}-${slugOf(ticket.summary)}`.replace(/-+$/, "");

const moving = (ticket: Ticket): string => `rup jira move --key ${ticket.key} --status <status>`;

export const startPrompt = (ticket: Ticket): string => `Deliver Jira ${ticket.key}: "${ticket.summary}".\n${ticket.url}\n\nRead it with rup jira view --key ${ticket.key}, move it to In progress, build it, and move it to In review when your PR's checks pass. To move it, run ${moving(ticket)}.`;

export const sendMessage = (ticket: Ticket): string => `Also deliver Jira ${ticket.key}: "${ticket.summary}" after your current work.\n${ticket.url}\n\nRead it with rup jira view --key ${ticket.key} and move it as you go with ${moving(ticket)}.`;

type Field = { readonly label: string; readonly name: string; readonly value: string; readonly mono?: true };

const field = (elements: Panel["elements"], id: string, made: Field): string => {
	elements[id] ??= { kind: "input", ...made };

	return id;
};

export type Status = { readonly name: string; readonly stage: Stage };

export type Offered = { readonly statuses: readonly Status[]; readonly agents: readonly Live[]; readonly sprint: string | null };

export const agentTone = (state: string): Tone => (state === "working" ? "pass" : state === "waiting" ? "waiting" : state === "failed" ? "fault" : "quiet");

const icon = (name: Icon): ItemMark => ({ kind: "icon", icon: name });

export const menuOf = (elements: Panel["elements"], ticket: Ticket, { statuses, agents, sprint }: Offered, backlog: boolean, cap: number): MenuItem[] => {
	const key = ticket.key;
	const start = `start-${key}`;

	elements[start] = {
		kind: "sheet",
		title: `Start an Agent to deliver ${key}`,
		fields: [
			field(elements, `${start}-name`, { label: "Name", name: "name", value: clip(nameOf(ticket)) }),
			field(elements, `${start}-branch`, { label: "Branch", name: "branch", value: branchOf(ticket), mono: true }),
			field(elements, `${start}-prompt`, { label: "First prompt", name: "prompt", value: startPrompt(ticket) }),
		],
		send: { label: "Send", action: { name: "jira.start", args: { key } } },
	};

	const sends = agents.slice(0, MAX_LIST).flatMap((agent): MenuItem[] => {
		if (Object.keys(elements).length + SEND_COST > cap) return [];

		const sheet = `send-${key}-${agent.id}`;

		elements[sheet] = {
			kind: "sheet",
			title: clip(`Send ${key} to ${agent.name}`),
			fields: [
				field(elements, `agent-${agent.id}`, { label: "Agent", name: "agent", value: clip(`${agent.name} · ${agent.state}`) }),
				field(elements, `branch-${agent.id}`, { label: "Branch", name: "branch", value: clip(agent.branch), mono: true }),
				field(elements, `message-${key}`, { label: "Message", name: "message", value: sendMessage(ticket) }),
			],
			send: { label: "Send", action: { name: "jira.send", args: { key, agent: agent.id } } },
		};

		return [{ kind: "action", id: `m-${key}-send-${agent.id}`, label: clip(agent.name), mark: { kind: "dot", tone: agentTone(agent.state) }, note: agent.state, action: { name: "jira.sheet", args: { key }, sheet } }];
	});

	const moves = statuses.slice(0, MAX_LIST).map(({ name, stage }, index): MenuItem => {
		const move: MenuItem = { kind: "action", id: `m-${key}-move-${index}`, label: clip(name), mark: { kind: "stage", stage }, action: { name: "jira.move", args: { key, status: name } } };

		return name === ticket.status ? { ...move, note: "✓" } : move;
	});

	const placing: MenuItem[] = !backlog
		? [{ kind: "submenu", label: "Move to", mark: icon("contrast"), items: moves }]
		: sprint === null
			? []
			: [{ kind: "action", id: `m-${key}-add`, label: clip(`Add to ${sprint}`), mark: icon("arrow-up-to-line"), key: "S", action: { name: "jira.add", args: { keys: [key] } } }];

	return [
		{ kind: "action", id: `m-${key}-start`, label: "Start an Agent to deliver", mark: icon("play"), key: "Enter", action: { name: "jira.sheet", args: { key }, sheet: start } },
		{ kind: "submenu", label: "Send to an Agent", mark: icon("arrow-right"), items: sends },
		{ kind: "separator" },
		...placing,
		{ kind: "action", id: `m-${key}-open`, label: "Open in Jira", mark: icon("arrow-up-right"), key: "O", action: { name: "jira.open", args: { key } } },
	];
};
