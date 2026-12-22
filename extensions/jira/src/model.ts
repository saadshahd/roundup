import type { Ticket } from "./rest.ts";

export type Filter = "mine" | "all";

export type Lane = "todo" | "progress" | "review";

export const laneOf = (ticket: Ticket): Lane | "done" => {
	if (ticket.category === "done") return "done";

	if (ticket.category === "new") return "todo";

	return /review|verify/i.test(ticket.status) ? "review" : "progress";
};

export const shows = (ticket: Ticket, owner: string, filter: Filter): boolean => filter === "all" || ticket.assignee === null || ticket.assignee.id === owner;

export const pointsUsed = (tickets: readonly Ticket[]): number => tickets.reduce((sum, ticket) => sum + (ticket.points ?? 0), 0);
