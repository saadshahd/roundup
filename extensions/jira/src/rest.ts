import { isDeepStrictEqual } from "node:util";
import { z } from "zod";
import { LANES, type Lane, laneOf } from "./lane.ts";

export type Ticket = {
	readonly key: string;
	readonly summary: string;
	readonly status: string;
	readonly category: "new" | "indeterminate" | "done";
	readonly points: number | null;
	readonly priority: string | null;
	readonly assignee: { readonly id: string; readonly name: string } | null;
	readonly url: string;
};

export type Sprint = {
	readonly name: string;
	readonly end: string;
	readonly tickets: readonly Ticket[];
};

export type Access = { readonly site: string; readonly email: string; readonly projectKey: string; readonly apiToken: string };

export type Failure =
	| { readonly kind: "unset"; readonly missing: readonly (keyof Access)[] }
	| { readonly kind: "signed-out" }
	| { readonly kind: "forbidden"; readonly line: string }
	| { readonly kind: "unreachable"; readonly line: string }
	| { readonly kind: "untrusted"; readonly line: string }
	| { readonly kind: "failed"; readonly line: string };

export type Reply<T> = { readonly ok: true; readonly value: T } | { readonly ok: false; readonly failure: Failure };

export type Read = { readonly sprint: Sprint | null; readonly backlog: readonly Ticket[]; readonly owner: string };

export type Detail = { readonly key: string; readonly status: string; readonly summary: string; readonly description: string };

export type Jira = {
	readonly view: (key: string) => Promise<Reply<Detail>>;
	readonly comment: (key: string, text: string) => Promise<Reply<null>>;
	readonly read: () => Promise<Reply<Read>>;
	readonly move: (key: string, status: string) => Promise<Reply<null>>;
	readonly moveToLane: (key: string, lane: Lane) => Promise<Reply<null>>;
	readonly add: (keys: readonly string[]) => Promise<Reply<null>>;
};

export type Send = (url: string, init: RequestInit) => Promise<Response>;

type Query = Readonly<Record<string, string>>;

type Get = <T>(path: string, schema: z.ZodType<T>, query?: Query) => Promise<Reply<T>>;

type Page<T> = { readonly items: readonly T[]; readonly next: Query | null };

type Written = { readonly transition: { readonly id: string } } | { readonly issues: readonly string[] } | { readonly body: string };

type Post = (path: string, body: Written) => Promise<Reply<null>>;

type Place = { readonly owner: string; readonly board: number; readonly pointsFields: readonly string[] };

const WAIT_MS = 30_000;

const PAGE = 100;

const MAX_ADDED = 50;

const Me = z.object({ accountId: z.string() });

const Board = z.object({
	id: z.number(),
	type: z.string(),
	location: z.object({ projectId: z.number().optional(), projectKey: z.string().optional() }).optional(),
});

const ActiveSprint = z.object({ id: z.number(), name: z.string(), endDate: z.string() });

const Configuration = z.object({ estimation: z.object({ field: z.object({ fieldId: z.string() }).optional() }).optional() });

const Field = z.object({ id: z.string(), name: z.string(), scope: z.object({ project: z.object({ id: z.string() }).optional() }).optional() });

const Issue = z.object({
	key: z.string(),
	fields: z.looseObject({
		summary: z.string(),
		status: z.object({ name: z.string(), statusCategory: z.object({ key: z.enum(["new", "indeterminate", "done"]).catch("new") }) }),
		assignee: z.object({ accountId: z.string(), displayName: z.string() }).nullish(),
		priority: z.object({ name: z.string() }).nullish().catch(null),
	}),
});

const Described = z.object({
	key: z.string(),
	fields: z.object({ summary: z.string(), status: z.object({ name: z.string() }), description: z.string().nullish().catch(null) }),
});

const Refusal = z.object({ errorMessages: z.array(z.string()) });

const Thrown = z.object({ message: z.string(), cause: z.object({ message: z.string(), code: z.string().optional().catch(undefined) }).optional().catch(undefined) });

const UNTRUSTED = /CERT|LEAF_SIGNATURE/;

const BoardPage = z
	.object({ startAt: z.number(), isLast: z.boolean(), values: z.array(Board) })
	.transform(({ startAt, isLast, values }): Page<z.infer<typeof Board>> => ({ items: values, next: isLast || values.length === 0 ? null : { startAt: `${startAt + values.length}` } }));

const IssuePage = z
	.object({ nextPageToken: z.string().nullish(), issues: z.array(Issue) })
	.transform(({ nextPageToken, issues }): Page<z.infer<typeof Issue>> => ({ items: issues, next: nextPageToken ? { nextPageToken } : null }));

const Transition = z.object({ id: z.string(), name: z.string(), to: z.object({ name: z.string(), statusCategory: z.object({ key: z.string() }).optional() }) });

type Transition = z.infer<typeof Transition>;

const Transitions = z.object({ transitions: z.array(Transition) });

const SprintPage = z.object({ values: z.array(ActiveSprint) });

const categoryOf = (key: string | undefined): Ticket["category"] => (key === "new" || key === "done" ? key : "indeterminate");

const dayOf = (iso: string): string => new Date(iso).toLocaleDateString("en-GB", { weekday: "short", day: "numeric", month: "short" }).replace(",", "");

const hostOf = (site: string): string => site.trim().replace(/^https?:\/\//i, "").replace(/\/.*$/, "");

const failed = (kind: "forbidden" | "unreachable" | "untrusted" | "failed", line: string): Reply<never> => ({ ok: false, failure: { kind, line } });

const refused = async (path: string, response: Response): Promise<Reply<never>> => {
	if (response.status === 401) return { ok: false, failure: { kind: "signed-out" } };

	const said = Refusal.safeParse(await response.json().catch(() => null));
	const line = (said.success ? said.data.errorMessages[0] : undefined) ?? `${path} answered ${response.status}`;

	return failed(response.status === 403 ? "forbidden" : "failed", line);
};

const requester =
	(access: Access, send: Send) =>
	async <T>(path: string, init: { readonly method: string; readonly body?: Written; readonly query?: Query }, parse: (response: Response) => Promise<Reply<T>>): Promise<Reply<T>> => {
		const host = hostOf(access.site);
		const authorization = `Basic ${Buffer.from(`${access.email.trim()}:${access.apiToken.trim()}`).toString("base64")}`;
		const headers = new Headers({ accept: "application/json", authorization });

		if (init.body !== undefined) headers.set("content-type", "application/json");

		try {
			const query = init.query === undefined ? "" : `?${new URLSearchParams(init.query)}`;
			const request: RequestInit = { headers, signal: AbortSignal.timeout(WAIT_MS) };

			if (init.method !== "GET") request.method = init.method;

			if (init.body !== undefined) request.body = JSON.stringify(init.body);

			const response = await send(`https://${host}${path}${query}`, request);

			if (!response.ok) return await refused(path, response);

			return await parse(response);
		} catch (error) {
			const { message, cause } = Thrown.parse(error);
			const code = cause?.code ?? "";

			return failed(UNTRUSTED.test(code) ? "untrusted" : "unreachable", `${host}: ${cause?.message || code || message}`);
		}
	};

const getter =
	(access: Access, send: Send): Get =>
	async <T>(path: string, schema: z.ZodType<T>, query: Query = {}): Promise<Reply<T>> =>
		requester(access, send)<T>(path, { method: "GET", query }, async (response): Promise<Reply<T>> => {
			const read = schema.safeParse(await response.json().catch(() => null));

			return read.success ? { ok: true, value: read.data } : failed("failed", `${path} did not answer the JSON read`);
		});

const poster =
	(access: Access, send: Send): Post =>
	(path, body) =>
		requester(access, send)(path, { method: "POST", body }, async () => ({ ok: true, value: null }));

const everyPage = async <T>(get: Get, path: string, schema: z.ZodType<Page<T>>, query: Query): Promise<Reply<readonly T[]>> => {
	const items: T[] = [];
	let next: Query | null = {};

	while (next !== null) {
		const page: Reply<Page<T>> = await get(path, schema, { ...query, ...next, maxResults: `${PAGE}` });

		if (!page.ok) return page;

		items.push(...page.value.items);
		next = page.value.next;
	}

	return { ok: true, value: items };
};

const findPoints = async (get: Get, board: z.infer<typeof Board>): Promise<Reply<readonly string[]>> => {
	const configured = await get(`/rest/agile/1.0/board/${board.id}/configuration`, Configuration);
	const estimate = configured.ok ? configured.value.estimation?.field?.fieldId : undefined;

	if (estimate !== undefined) return { ok: true, value: [estimate] };

	const fields = await get("/rest/api/3/field", z.array(Field));

	if (!fields.ok) return fields;

	const points = fields.value.filter((field) => /^story points?( estimate)?$/i.test(field.name));
	const own = points.filter((field) => field.scope?.project !== undefined && field.scope.project.id === `${board.location?.projectId}`);
	const found = own.length > 0 ? own : points.filter((field) => field.scope === undefined);

	return { ok: true, value: found.map((field) => field.id) };
};

const findBoard = async (get: Get, projectKey: string): Promise<Reply<z.infer<typeof Board>>> => {
	const boards = await everyPage(get, "/rest/agile/1.0/board", BoardPage, { projectKeyOrId: projectKey });

	if (!boards.ok) return boards;

	const sprinting = boards.value.filter((board) => board.type !== "kanban");
	const board = sprinting.find((candidate) => candidate.location?.projectKey === projectKey) ?? sprinting[0];

	return board === undefined ? failed("failed", `${projectKey} has no board with sprints`) : { ok: true, value: board };
};

export const createJira = (access: () => Promise<Access>, send: Send): Jira => {
	let known: { readonly access: Access; readonly place: Place } | undefined;

	const placeOf = async (get: Get, access: Access): Promise<Reply<Place>> => {
		if (known !== undefined && isDeepStrictEqual(known.access, access)) return { ok: true, value: known.place };

		const projectKey = access.projectKey.trim().toUpperCase();

		const [me, board] = await Promise.all([get("/rest/api/3/myself", Me), findBoard(get, projectKey)]);

		if (!me.ok) return me;

		if (!board.ok) return board;

		const points = await findPoints(get, board.value);
		const place = { owner: me.value.accountId, board: board.value.id, pointsFields: points.ok ? points.value : [] };

		if (points.ok) known = { access, place };

		return { ok: true, value: place };
	};

	const given = async (): Promise<Reply<Access>> => {
		const got = await access();
		const missing = (["site", "email", "projectKey", "apiToken"] as const).filter((name) => got[name].trim() === "");

		return missing.length > 0 ? { ok: false, failure: { kind: "unset", missing } } : { ok: true, value: got };
	};

	const read = async (): Promise<Reply<Read>> => {
		const opened = await given();

		if (!opened.ok) return opened;

		const access = opened.value;
		const get = getter(access, send);
		const place = await placeOf(get, access);

		if (!place.ok) return place;

		const { owner, board, pointsFields } = place.value;

		const ticketOf = ({ key, fields }: z.infer<typeof Issue>): Ticket => ({
			key,
			summary: fields.summary,
			status: fields.status.name,
			category: fields.status.statusCategory.key,
			points: pointsFields.map((id) => z.number().safeParse(fields[id]).data).find((value) => value !== undefined) ?? null,
			priority: fields.priority?.name ?? null,
			assignee: fields.assignee ? { id: fields.assignee.accountId, name: fields.assignee.displayName } : null,
			url: `https://${hostOf(access.site)}/browse/${key}`,
		});

		const tickets = async (path: string): Promise<Reply<readonly Ticket[]>> => {
			const issues = await everyPage(get, path, IssuePage, { fields: ["summary", "status", "assignee", "priority", ...pointsFields].join(",") });

			return issues.ok ? { ok: true, value: issues.value.map(ticketOf) } : issues;
		};

		const activeSprint = async (): Promise<Reply<Sprint | null>> => {
			const active = await get(`/rest/agile/1.0/board/${board}/sprint`, SprintPage, { state: "active" });

			if (!active.ok) return active;

			const sprint = active.value.values[0];

			if (sprint === undefined) return { ok: true, value: null };

			const inside = await tickets(`/rest/software/1.0/sprint/${sprint.id}/issue`);

			return inside.ok ? { ok: true, value: { name: sprint.name, end: dayOf(sprint.endDate), tickets: inside.value } } : inside;
		};

		const [sprint, backlog] = await Promise.all([activeSprint(), tickets(`/rest/software/1.0/board/${board}/backlog`)]);

		if (!sprint.ok) return sprint;

		if (!backlog.ok) return backlog;

		return { ok: true, value: { sprint: sprint.value, backlog: backlog.value, owner } };
	};

	const transit = async (key: string, status: string, pick: (transitions: readonly Transition[]) => Transition | undefined): Promise<Reply<null>> => {
		const opened = await given();

		if (!opened.ok) return opened;

		const path = `/rest/api/3/issue/${encodeURIComponent(key)}/transitions`;
		const options = await getter(opened.value, send)(path, Transitions);

		if (!options.ok) return options;

		const wanted = pick(options.value.transitions);

		if (wanted === undefined) return failed("failed", `${key} cannot move to ${status}; it can move to ${[...new Set(options.value.transitions.map((transition) => transition.to.name))].join(", ")}`);

		return poster(opened.value, send)(path, { transition: { id: wanted.id } });
	};

	const move = (key: string, status: string): Promise<Reply<null>> =>
		transit(key, status, (transitions) => transitions.find((transition) => transition.to.name === status) ?? transitions.find((transition) => transition.name === status));

	const moveToLane = (key: string, lane: Lane): Promise<Reply<null>> =>
		transit(key, LANES.find((each) => each.id === lane)?.title ?? lane, (transitions) => transitions.find((transition) => laneOf({ status: transition.to.name, category: categoryOf(transition.to.statusCategory?.key) }) === lane));

	const add = async (keys: readonly string[]): Promise<Reply<null>> => {
		const opened = await given();

		if (!opened.ok) return opened;

		const get = getter(opened.value, send);
		const place = await placeOf(get, opened.value);

		if (!place.ok) return place;

		const active = await get(`/rest/agile/1.0/board/${place.value.board}/sprint`, SprintPage, { state: "active" });

		if (!active.ok) return active;

		const sprint = active.value.values[0];

		if (sprint === undefined) return failed("failed", "There is no active sprint to add to");

		const post = poster(opened.value, send);

		for (let from = 0; from < keys.length; from += MAX_ADDED) {
			const added = await post(`/rest/agile/1.0/sprint/${sprint.id}/issue`, { issues: keys.slice(from, from + MAX_ADDED) });

			if (!added.ok) return added;
		}

		return { ok: true, value: null };
	};

	const view = async (key: string): Promise<Reply<Detail>> => {
		const opened = await given();

		if (!opened.ok) return opened;

		const found = await getter(opened.value, send)(`/rest/api/2/issue/${encodeURIComponent(key)}`, Described, { fields: "summary,status,description" });

		return found.ok ? { ok: true, value: { key: found.value.key, status: found.value.fields.status.name, summary: found.value.fields.summary, description: found.value.fields.description ?? "" } } : found;
	};

	const comment = async (key: string, text: string): Promise<Reply<null>> => {
		const opened = await given();

		if (!opened.ok) return opened;

		return poster(opened.value, send)(`/rest/api/2/issue/${encodeURIComponent(key)}/comment`, { body: text });
	};

	return { read, move, moveToLane, add, view, comment };
};
