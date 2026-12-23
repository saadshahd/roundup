import { lineOf } from "./panel.ts";
import type { Said } from "./pull.ts";
import type { Jira, Reply } from "./rest.ts";

const said = <T>(reply: Reply<T>, say: (value: T) => string): Said => (reply.ok ? { done: true, say: say(reply.value) } : { deny: lineOf(reply.failure) });

export const createCommands = (jira: Jira) => ({
	view: async (key: string): Promise<Said> => said(await jira.view(key), (ticket) => `${ticket.key}\nStatus: ${ticket.status}\nSummary: ${ticket.summary}\n\n${ticket.description}`.trimEnd()),
	move: async (key: string, status: string): Promise<Said> => said(await jira.move(key, status), () => `${key} moved to ${status}`),
	comment: async (key: string, text: string): Promise<Said> => said(await jira.comment(key, text), () => `Commented on ${key}`),
});
