import type { Stage } from "../../../packages/contracts/generated/extension_board/Stage";

export type Lane = "todo" | "progress" | "review";

export const LANES: readonly { readonly id: Lane; readonly title: string }[] = [
	{ id: "todo", title: "To do" },
	{ id: "progress", title: "In progress" },
	{ id: "review", title: "In review" },
];

export const STAGES = { todo: "todo", progress: "started", review: "review", done: "done" } as const satisfies Record<Lane | "done", Stage>;

export const laneOf = (ticket: { readonly status: string; readonly category: "new" | "indeterminate" | "done" }): Lane | "done" => {
	if (ticket.category === "done") return "done";

	if (ticket.category === "new") return "todo";

	return /review|verify/i.test(ticket.status) ? "review" : "progress";
};
