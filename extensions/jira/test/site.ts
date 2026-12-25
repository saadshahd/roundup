import { createBoard, type Host } from "../src/board.ts";
import { panelOf } from "../src/panel.ts";
import { type Access, createJira, type Jira, type Send } from "../src/rest.ts";
import type { Element } from "../../../packages/contracts/generated/extension/Element";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";

export type Raw = { key: string; summary: string; status: string; category: string; points: number | null; assignee: { accountId: string; displayName: string } | null };

const ME = { accountId: "me", displayName: "Mo" };

export const raw = (key: string, status: string, category: string, over: Partial<Raw> = {}): Raw => ({ key, summary: `Do ${key}`, status, category, points: 2, assignee: null, ...over });

type RawSprint = { name: string; endDate: string; tickets: Raw[] };

export const SPRINT: RawSprint = { name: "Sprint 7", endDate: "2026-12-30T12:00:00.000Z", tickets: [raw("A-1", "To Do", "new", { assignee: ME }), raw("A-2", "Doing", "indeterminate", { assignee: ME }), raw("A-3", "Code Review", "indeterminate"), raw("A-4", "Verify", "indeterminate"), raw("A-5", "Done", "done"), raw("A-6", "To Do", "new", { assignee: { accountId: "other", displayName: "Oz" }, points: 3 })] };

const BACKLOG: Raw[] = [raw("B-1", "To Do", "new"), raw("B-2", "To Do", "new", { assignee: ME, points: null })];

export const ACCESS: Access = { site: "https://acme.atlassian.net/", email: "mo@acme.test", projectKey: "a", apiToken: "s3cret-token" };

export const BOARD = { id: 12, name: "A board", type: "simple", location: { projectId: 900, projectKey: "A" } };

export const POINTS = "customfield_10016";

const SERVER_PAGE = 50;

export type Site = { sprints: RawSprint[]; backlog: Raw[]; boards: object[]; configuration: object; fields: object[]; pointsField: string };

const SITE: Site = { sprints: [SPRINT], backlog: BACKLOG, boards: [BOARD], configuration: { id: 12, estimation: { type: "field", field: { fieldId: POINTS, displayName: "Story point estimate" } } }, fields: [], pointsField: POINTS };

const issuesOf = (tickets: Raw[], url: URL, pointsField: string) => {
	const startAt = Number(url.searchParams.get("nextPageToken"));
	const asked = url.searchParams.get("fields")?.split(",") ?? [];

	const issues = tickets.slice(startAt, startAt + SERVER_PAGE).map((ticket, index) => {
		const all = Object.entries({ summary: ticket.summary, assignee: ticket.assignee, status: { name: ticket.status, id: "3", statusCategory: { key: ticket.category, name: ticket.category } }, [pointsField]: ticket.points });

		return { id: `${startAt + index}`, key: ticket.key, fields: Object.fromEntries(all.filter(([name]) => asked.includes(name))) };
	});

	const next = startAt + SERVER_PAGE;

	return next < tickets.length ? { isLast: false, nextPageToken: `${next}`, issues } : { isLast: true, issues };
};

const answerOf = (site: Site, url: URL): object | undefined => {
	const sprint = site.sprints[0];

	const answers = new Map<string, () => object>(Object.entries({
		"/rest/api/3/myself": () => ({ ...ME, emailAddress: ACCESS.email }),
		"/rest/api/3/field": () => site.fields,
		"/rest/agile/1.0/board": () => ({ maxResults: SERVER_PAGE, startAt: 0, isLast: true, values: url.searchParams.get("projectKeyOrId") === "A" ? site.boards : [] }),
		"/rest/agile/1.0/board/12/configuration": () => site.configuration,
		"/rest/agile/1.0/board/12/sprint": () => ({ maxResults: SERVER_PAGE, startAt: 0, isLast: true, values: url.searchParams.get("state") === "active" && sprint !== undefined ? [{ id: 48, state: "active", name: sprint.name, startDate: "2026-12-16T12:00:00.000Z", endDate: sprint.endDate, goal: "", originBoardId: 12 }] : [] }),
		"/rest/software/1.0/sprint/48/issue": () => issuesOf(sprint?.tickets ?? [], url, site.pointsField),
		"/rest/software/1.0/board/12/backlog": () => issuesOf(site.backlog, url, site.pointsField),
	}));

	return answers.get(url.pathname)?.();
};

type Call = { url: URL; init: RequestInit };

export const serve = (over: Partial<Site> = {}): Send & { calls: Call[] } => {
	const calls: Call[] = [];

	const send: Send = async (to, init) => {
		const url = new URL(to);

		calls.push({ url, init });

		const answer = answerOf({ ...SITE, ...over }, url);

		return answer === undefined ? Response.json({ errorMessages: [`no ${url.pathname}`] }, { status: 404 }) : Response.json(answer);
	};

	return Object.assign(send, { calls });
};

export const jiraOf = (send: Send, over: Partial<Access> = {}): Jira => createJira(async () => ({ ...ACCESS, ...over }), send);

export const readsOf = (calls: Call[]): number => calls.filter(({ url }) => url.pathname.endsWith("/backlog")).length;

export const readOf = async (over: Partial<Site> = {}) => {
	const read = await jiraOf(serve(over)).read();

	if (!read.ok) throw new Error(JSON.stringify(read.failure));

	return read.value;
};

export const panelFor = async (over: Partial<Site> = {}, filter: "mine" | "all" = "mine", part: "board" | "backlog" = "board"): Promise<Panel> => panelOf({ read: await readOf(over), part, filter, linked: {}, ticked: new Set() });

export const el = <K extends Element["kind"]>(panel: Panel, id: string, kind: K): Extract<Element, { kind: K }> => {
	const found = panel.elements[id];

	if (found === undefined || !isKind(found, kind)) throw new Error(`${id} is not a ${kind}`);

	return found;
};

const isKind = <K extends Element["kind"]>(element: Element, kind: K): element is Extract<Element, { kind: K }> => element.kind === kind;

export const last = (shown: Panel[]): Panel => {
	const panel = shown.at(-1);

	if (panel === undefined) throw new Error("nothing shown");

	return panel;
};

export const columnOf = (panel: Panel, key: string): string | undefined => el(panel, "board", "columns").columns.find((column) => column.cards.includes(`card-${key}`))?.title;

export const textOf = (panel: Panel): string[] => Object.values(panel.elements).flatMap((element) => (element.kind === "text" || element.kind === "heading" ? [element.text] : []));

export type Kept = { filter: "mine" | "all" | null; links: Record<string, string> };

export const memory = (kept: Kept = { filter: null, links: {} }, writes: unknown[] = []): Pick<Host, "filter" | "setFilter" | "links" | "setLinks" | "spawn" | "send" | "open" | "pull" | "passed" | "reviewed" | "setReviewed"> => ({
	spawn: async () => ({ id: "new" }),
	pull: async () => ({ id: "pulling" }),
	passed: async () => false,
	reviewed: async () => ({}),
	setReviewed: async () => undefined,
	send: async () => undefined,
	open: async () => undefined,
	filter: async () => kept.filter,
	setFilter: async (filter) => void ((kept.filter = filter), writes.push(filter)),
	links: async () => kept.links,
	setLinks: async (links) => void ((kept.links = { ...links }), writes.push(links)),
});

export const TODOS = { create: async () => ({ id: 1 }), assign: async () => ({}), ask: async () => ({}), update: async () => ({}), comments: async () => [], comment: async () => ({}), complete: async () => ({}), list: async () => [] };

export const writing = (fail: string | null = null): Send & { calls: string[] } => {
	const base = serve();
	const calls: string[] = [];
	const statuses = ["Doing", "To Do", "Code Review", "Verify", "Done"];

	const send: Send = async (to, init) => {
		const url = new URL(to);
		const move = /^\/rest\/api\/3\/issue\/([^/]+)\/transitions$/.exec(url.pathname);

		if (move !== null && init.method !== "POST") return Response.json({ transitions: statuses.map((status) => ({ id: `t-${status}`, name: `Go ${status}`, to: { name: status, statusCategory: { key: status === "To Do" ? "new" : status === "Done" ? "done" : "indeterminate" } } })) });

		const call = move !== null ? `move ${move[1]} ${String(JSON.parse(String(init.body)).transition.id).slice(2)}` : url.pathname === "/rest/agile/1.0/sprint/48/issue" && init.method === "POST" ? `add ${JSON.parse(String(init.body)).issues.join(",")}` : null;

		if (call === null) return base(to, init);

		calls.push(call);

		return call.includes(fail ?? "\0") ? Response.json({ errorMessages: ["boom: no such transition"] }, { status: 400 }) : new Response(null, { status: 204 });
	};

	return Object.assign(send, { calls });
};

export const driven = (exec: Send, over: Partial<Host> = {}) => {
	const shown: Panel[] = [];
	const spawned: { name: string; branch: string; prompt: string }[] = [];
	const sent: { agent: string; body: string }[] = [];
	const opened: string[] = [];
	const store: Kept = { filter: "all", links: {} };

	const board = createBoard({
		jira: jiraOf(exec),
		show: async (panel) => void shown.push(panel),
		agents: async () => [{ id: "ag1", name: "Ada", state: "waiting", branch: "a-9-x" }],
		...memory(store),
		spawn: async (params) => (spawned.push(params), { id: "ag1" }),
		send: async (agent, body) => void sent.push({ agent, body }),
		open: async (url) => void opened.push(url),
		...over,
	});

	return { board, shown, spawned, sent, opened, store };
};
