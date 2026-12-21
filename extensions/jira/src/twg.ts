import { execFile } from "node:child_process";
import { z } from "zod";

export type Ticket = {
	readonly key: string;
	readonly summary: string;
	readonly status: string;
	readonly category: "new" | "indeterminate" | "done";
	readonly points: number | null;
	readonly assignee: string | null;
	readonly url: string;
};

export type Sprint = {
	readonly name: string;
	readonly end: string;
	readonly capacity: number | null;
	readonly tickets: readonly Ticket[];
};

export type Failure = { readonly kind: "missing" } | { readonly kind: "signed-out" } | { readonly kind: "failed"; readonly line: string };

export type Reply<T> = { readonly ok: true; readonly value: T } | { readonly ok: false; readonly failure: Failure };

export type Exec = (args: readonly string[]) => Promise<{ readonly code: number; readonly stdout: string; readonly stderr: string } | "missing">;

const SIGNED_OUT = /not (?:signed|logged) in|twg login|unauthenticated/i;

export const spawnTwg: Exec = (args) =>
	new Promise((resolve) => {
		execFile("twg", [...args], { encoding: "utf8", maxBuffer: 32 * 1024 * 1024 }, (error, stdout, stderr) => {
			if (error === null) resolve({ code: 0, stdout, stderr });
			else if ("code" in error && error.code === "ENOENT") resolve("missing");
			else resolve({ code: Number(error.code) || 1, stdout, stderr });
		});
	});

const TicketJson = z
	.object({
		key: z.string(),
		summary: z.string(),
		status: z.object({ name: z.string(), category: z.enum(["new", "indeterminate", "done"]) }),
		points: z.number().nullable().default(null),
		assignee: z.object({ id: z.string() }).nullable().default(null),
		url: z.string(),
	})
	.transform((ticket): Ticket => ({ key: ticket.key, summary: ticket.summary, status: ticket.status.name, category: ticket.status.category, points: ticket.points, assignee: ticket.assignee?.id ?? null, url: ticket.url }));

const SprintJson = z.object({ name: z.string(), end: z.string(), capacity: z.number().nullable().default(null), tickets: z.array(TicketJson) });

const BacklogJson = z.object({ tickets: z.array(TicketJson) });

const WhoJson = z.object({ id: z.string() });

const VERBS = {
	sprint: ["jira", "sprint", "active", "--json"],
	backlog: ["jira", "backlog", "--json"],
	whoami: ["whoami", "--json"],
} as const;

const firstLine = (text: string): string => text.split("\n").find((line) => line.trim() !== "")?.trim() ?? "twg failed";

const callTwg = async <T>(exec: Exec, verb: keyof typeof VERBS, schema: z.ZodType<T>): Promise<Reply<T>> => {
	const ran = await exec(VERBS[verb]);

	if (ran === "missing") return { ok: false, failure: { kind: "missing" } };

	if (ran.code !== 0) return { ok: false, failure: SIGNED_OUT.test(ran.stderr) ? { kind: "signed-out" } : { kind: "failed", line: firstLine(ran.stderr) } };

	try {
		return { ok: true, value: schema.parse(JSON.parse(ran.stdout)) };
	} catch {
		return { ok: false, failure: { kind: "failed", line: `twg ${VERBS[verb].slice(0, -1).join(" ")} did not print the JSON read` } };
	}
};

export type Read = { readonly sprint: Sprint; readonly backlog: readonly Ticket[]; readonly owner: string };

export const readJira = async (exec: Exec): Promise<Reply<Read>> => {
	const [sprint, backlog, who] = await Promise.all([callTwg(exec, "sprint", SprintJson), callTwg(exec, "backlog", BacklogJson), callTwg(exec, "whoami", WhoJson)]);

	if (!sprint.ok) return sprint;

	if (!backlog.ok) return backlog;

	if (!who.ok) return who;

	return { ok: true, value: { sprint: sprint.value, backlog: backlog.value.tickets, owner: who.value.id } };
};

const writeTwg = async (exec: Exec, args: readonly string[]): Promise<Reply<null>> => {
	const ran = await exec(args);

	if (ran === "missing") return { ok: false, failure: { kind: "missing" } };

	if (ran.code !== 0) return { ok: false, failure: SIGNED_OUT.test(ran.stderr) ? { kind: "signed-out" } : { kind: "failed", line: firstLine(ran.stderr) } };

	return { ok: true, value: null };
};

export const moveTicket = (exec: Exec, key: string, status: string): Promise<Reply<null>> => writeTwg(exec, ["jira", "move", key, status, "--json"]);

export const addToSprint = (exec: Exec, key: string): Promise<Reply<null>> => writeTwg(exec, ["jira", "sprint", "add", key, "--json"]);
