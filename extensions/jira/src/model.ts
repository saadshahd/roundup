import type { Ticket } from "./rest.ts";

export type Filter = "mine" | "all";

export type Shown = "board" | "backlog";

export const shows = (ticket: Ticket, owner: string, filter: Filter): boolean => filter === "all" || ticket.assignee === null || ticket.assignee.id === owner;

export const pointsUsed = (tickets: readonly Ticket[]): number => tickets.reduce((sum, ticket) => sum + (ticket.points ?? 0), 0);
