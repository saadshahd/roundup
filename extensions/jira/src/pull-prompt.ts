import { pointsUsed } from "./model.ts";
import type { Read } from "./rest.ts";

const MAX_KEYS = 60;

export const pullName = "Pull tickets";

export const pullPrompt = (read: Read): string => {
	const keys = read.backlog.slice(0, MAX_KEYS).map((ticket) => ticket.key);
	const more = read.backlog.length - keys.length;
	const sprint = read.sprint === null ? "the active sprint" : `${read.sprint.name}, which holds ${pointsUsed(read.sprint.tickets)} points`;

	return `Pick backlog tickets worth adding to ${sprint}, highest priority first.\nBacklog: ${keys.join(", ")}${more > 0 ? ` and ${more} more` : ""}.\n\nRead each with rup jira view --key <key>. When you have chosen, run rup jira pull --keys <key>,<key> once: it asks the owner and adds nothing until they answer yes. Never add tickets yourself.`;
};
