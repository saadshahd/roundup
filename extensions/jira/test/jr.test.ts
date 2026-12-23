import { readFileSync } from "node:fs";
import { isDeepStrictEqual } from "node:util";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createBoard, type Host } from "../src/board.ts";
import { register } from "../src/index.ts";
import type { MenuItem } from "../../../packages/contracts/generated/extension_board/MenuItem";
import { panelOf } from "../src/panel.ts";
import { type Access, createJira, type Jira, type Send } from "../src/rest.ts";
import type { Element } from "../../../packages/contracts/generated/extension/Element";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";

type Raw = { key: string; summary: string; status: string; category: string; points: number | null; assignee: { accountId: string; displayName: string } | null };

const ME = { accountId: "me", displayName: "Mo" };

const raw = (key: string, status: string, category: string, over: Partial<Raw> = {}): Raw => ({ key, summary: `Do ${key}`, status, category, points: 2, assignee: null, ...over });

type RawSprint = { name: string; endDate: string; tickets: Raw[] };

const SPRINT: RawSprint = { name: "Sprint 7", endDate: "2026-12-30T12:00:00.000Z", tickets: [raw("A-1", "To Do", "new", { assignee: ME }), raw("A-2", "Doing", "indeterminate", { assignee: ME }), raw("A-3", "Code Review", "indeterminate"), raw("A-4", "Verify", "indeterminate"), raw("A-5", "Done", "done"), raw("A-6", "To Do", "new", { assignee: { accountId: "other", displayName: "Oz" }, points: 3 })] };

const BACKLOG: Raw[] = [raw("B-1", "To Do", "new"), raw("B-2", "To Do", "new", { assignee: ME, points: null })];

const ACCESS: Access = { site: "https://acme.atlassian.net/", email: "mo@acme.test", projectKey: "a", apiToken: "s3cret-token" };

const BOARD = { id: 12, name: "A board", type: "simple", location: { projectId: 900, projectKey: "A" } };

const POINTS = "customfield_10016";

const SERVER_PAGE = 50;

type Site = { sprints: RawSprint[]; backlog: Raw[]; boards: object[]; configuration: object; fields: object[]; pointsField: string };

const SITE: Site = { sprints: [SPRINT], backlog: BACKLOG, boards: [BOARD], configuration: { id: 12, estimation: { type: "field", field: { fieldId: POINTS, displayName: "Story point estimate" } } }, fields: [], pointsField: POINTS };

const issuesOf = (tickets: Raw[], url: URL, pointsField: string) => {
	const startAt = Number(url.searchParams.get("startAt"));
	const asked = url.searchParams.get("fields")?.split(",") ?? [];

	const issues = tickets.slice(startAt, startAt + SERVER_PAGE).map((ticket, index) => {
		const all = Object.entries({ summary: ticket.summary, assignee: ticket.assignee, status: { name: ticket.status, id: "3", statusCategory: { key: ticket.category, name: ticket.category } }, [pointsField]: ticket.points });

		return { id: `${startAt + index}`, key: ticket.key, fields: Object.fromEntries(all.filter(([name]) => asked.includes(name))) };
	});

	return { startAt, maxResults: SERVER_PAGE, total: tickets.length, issues };
};

const answerOf = (site: Site, url: URL): object | undefined => {
	const sprint = site.sprints[0];

	const answers = new Map<string, () => object>(Object.entries({
		"/rest/api/3/myself": () => ({ ...ME, emailAddress: ACCESS.email }),
		"/rest/api/3/field": () => site.fields,
		"/rest/agile/1.0/board": () => ({ maxResults: SERVER_PAGE, startAt: 0, isLast: true, values: url.searchParams.get("projectKeyOrId") === "A" ? site.boards : [] }),
		"/rest/agile/1.0/board/12/configuration": () => site.configuration,
		"/rest/agile/1.0/board/12/sprint": () => ({ maxResults: SERVER_PAGE, startAt: 0, isLast: true, values: url.searchParams.get("state") === "active" && sprint !== undefined ? [{ id: 48, state: "active", name: sprint.name, startDate: "2026-12-16T12:00:00.000Z", endDate: sprint.endDate, goal: "", originBoardId: 12 }] : [] }),
		"/rest/agile/1.0/sprint/48/issue": () => issuesOf(sprint?.tickets ?? [], url, site.pointsField),
		"/rest/agile/1.0/board/12/backlog": () => issuesOf(site.backlog, url, site.pointsField),
	}));

	return answers.get(url.pathname)?.();
};

type Call = { url: URL; init: RequestInit };

const serve = (over: Partial<Site> = {}): Send & { calls: Call[] } => {
	const calls: Call[] = [];

	const send: Send = async (to, init) => {
		const url = new URL(to);

		calls.push({ url, init });

		const answer = answerOf({ ...SITE, ...over }, url);

		return answer === undefined ? Response.json({ errorMessages: [`no ${url.pathname}`] }, { status: 404 }) : Response.json(answer);
	};

	return Object.assign(send, { calls });
};

const jiraOf = (send: Send, over: Partial<Access> = {}): Jira => createJira(async () => ({ ...ACCESS, ...over }), send);

const readsOf = (calls: Call[]): number => calls.filter(({ url }) => url.pathname.endsWith("/backlog")).length;

const readOf = async (over: Partial<Site> = {}) => {
	const read = await jiraOf(serve(over)).read();

	if (!read.ok) throw new Error(JSON.stringify(read.failure));

	return read.value;
};

const panelFor = async (over: Partial<Site> = {}, filter: "mine" | "all" = "mine"): Promise<Panel> => panelOf({ read: await readOf(over), filter, linked: {}, ticked: new Set() });

const el = <K extends Element["kind"]>(panel: Panel, id: string, kind: K): Extract<Element, { kind: K }> => {
	const found = panel.elements[id];

	if (found === undefined || !isKind(found, kind)) throw new Error(`${id} is not a ${kind}`);

	return found;
};

const isKind = <K extends Element["kind"]>(element: Element, kind: K): element is Extract<Element, { kind: K }> => element.kind === kind;

const last = (shown: Panel[]): Panel => {
	const panel = shown.at(-1);

	if (panel === undefined) throw new Error("nothing shown");

	return panel;
};

const columnOf = (panel: Panel, key: string): string | undefined => el(panel, "board", "columns").columns.find((column) => column.cards.includes(`card-${key}`))?.title;

const textOf = (panel: Panel): string[] => Object.values(panel.elements).flatMap((element) => (element.kind === "text" || element.kind === "heading" ? [element.text] : []));

type Kept = { filter: "mine" | "all" | null; links: Record<string, string> };

const memory = (kept: Kept = { filter: null, links: {} }, writes: unknown[] = []): Pick<Host, "filter" | "setFilter" | "links" | "setLinks" | "spawn" | "send" | "open"> => ({
	spawn: async () => ({ id: "new" }),
	send: async () => undefined,
	open: async () => undefined,
	filter: async () => kept.filter,
	setFilter: async (filter) => void ((kept.filter = filter), writes.push(filter)),
	links: async () => kept.links,
	setLinks: async (links) => void ((kept.links = { ...links }), writes.push(links)),
});

afterEach(() => {
	vi.restoreAllMocks();
	vi.useRealTimers();
	vi.unstubAllGlobals();
});

describe("JR1", () => {
	it("jr1_every_call_is_a_signed_get_to_the_owners_site", async () => {
		const send = serve();

		await jiraOf(send).read();

		expect(new Set(send.calls.map(({ url }) => url.origin))).toEqual(new Set(["https://acme.atlassian.net"]));
		expect(send.calls.every(({ init }) => init.method === undefined && init.body === undefined)).toBe(true);
		expect(new Set(send.calls.map(({ init }) => new Headers(init.headers).get("authorization")))).toEqual(new Set([`Basic ${btoa("mo@acme.test:s3cret-token")}`]));
	});

	it("jr1_the_token_is_a_secret_setting_and_reaches_no_store_log_or_panel", async () => {
		const manifest: { settings: { name: string; type: string }[] } = JSON.parse(readFileSync(new URL("../rup-extension.json", import.meta.url), "utf8"));

		expect(manifest.settings.map(({ name, type }) => [name, type])).toEqual([["site", "text"], ["email", "text"], ["projectKey", "text"], ["apiToken", "secret"]]);

		const logged = [vi.spyOn(console, "log"), vi.spyOn(console, "error")];
		const kept: unknown[] = [];

		const failing: Send = async () => {
			throw new TypeError("fetch failed", { cause: Object.assign(new Error("reset"), { code: "ECONNRESET" }) });
		};

		for (const send of [serve(), failing]) {
			const board = createBoard({ jira: jiraOf(send), show: async (panel) => void kept.push(panel), agents: async () => [], ...memory(undefined, kept) });

			await board.select(true);
			await board.select(false);
		}

		const seen = JSON.stringify([logged.flatMap((spy) => spy.mock.calls), kept]);

		expect(kept).toHaveLength(2);
		expect(seen).not.toContain("s3cret-token");
		expect(seen).not.toContain(btoa("mo@acme.test:s3cret-token"));
	});

	it("jr1_the_token_is_read_only_when_jira_is_read", async () => {
		type Dollar = Parameters<typeof register>[2];

		type Selected = (dollar: Dollar, request: { args: { selected: boolean } }) => Promise<void>;

		const send = serve();
		const secret = vi.fn(async () => ACCESS.apiToken);
		const { apiToken: _, ...settings } = ACCESS;
		const $: Dollar = { settings: { get: async () => settings, secret }, store: { get: async () => null, set: async () => ({}) }, rail: { tree: async () => [] }, agents: { spawn: async () => ({ id: "new" }) }, messages: { send: async () => ({}) }, daemon: { ping: async () => ({ project: "/p" }) } };
		const hooks: Selected[] = [];
		const on = (_event: string, _spec: { name: string } | Selected | ((dollar: Dollar, frame: { action: string; args: object }) => Promise<void>), hook?: Selected) => (hook === undefined ? {} : { hooks: hooks.push(hook) });

		vi.stubGlobal("fetch", send);
		register(Object.assign(on, { show: async () => {} }), null, $);
		expect(secret).not.toHaveBeenCalled();

		for (const selected of [true, false]) await hooks[0]?.($, { args: { selected } });

		expect(secret).toHaveBeenCalledWith({ name: "apiToken" });
		expect(new Headers(send.calls[0]?.init.headers).get("authorization")).toBe(`Basic ${btoa("mo@acme.test:s3cret-token")}`);
	});

	const bundled = (settings: Partial<Access>) => {
		type Dollar = Parameters<typeof register>[2];

		type Selected = (dollar: Dollar, request: { args: { selected: boolean } }) => Promise<void>;

		const { apiToken, ...rest } = { ...ACCESS, ...settings };
		const shown: Panel[] = [];
		const specs: { name: string; args?: unknown }[] = [];
		const hooks: Selected[] = [];
		const $: Dollar = { settings: { get: async () => rest, secret: async () => apiToken }, store: { get: async () => null, set: async () => ({}) }, rail: { tree: async () => [] }, agents: { spawn: async () => ({ id: "new" }) }, messages: { send: async () => ({}) }, daemon: { ping: async () => ({ project: "/p" }) } };

		const on = (_event: string, spec: { name: string; args?: unknown } | Selected | ((dollar: Dollar, frame: { action: string; args: object }) => Promise<void>), hook?: Selected) => {
			if (hook !== undefined && "name" in spec) specs.push(spec);

			return hook === undefined ? {} : { hooks: hooks.push(hook) };
		};

		vi.stubGlobal("fetch", serve());
		register(Object.assign(on, { show: async (panel: Panel) => void shown.push(panel) }), null, $);

		return { shown, specs, select: (selected: boolean) => hooks[0]?.($, { args: { selected } }) };
	};

	it("jr27_selected_declares_its_boolean_argument", () => {
		expect(bundled({}).specs).toEqual([expect.objectContaining({ name: "jira.selected", args: [{ key: "selected", type: "boolean", required: true }] })]);
	});

	it("jr27_the_first_selection_shows_a_panel", async () => {
		const ready = bundled({});

		await ready.select(true);
		expect(ready.shown).toHaveLength(1);
		expect(JSON.stringify(ready.shown[0])).toContain("A-1");

		const unset = bundled({ site: "" });

		await unset.select(true);
		expect(unset.shown).toHaveLength(1);
		expect(JSON.stringify(unset.shown[0])).toContain("site");
	});

	it("jr1_each_failure_is_named", async () => {
		const answering = (status: number, body: string) => jiraOf(async () => new Response(body, { status })).read();

		expect(await jiraOf(serve(), { site: " ", apiToken: "" }).read()).toEqual({ ok: false, failure: { kind: "unset", missing: ["site", "apiToken"] } });
		expect(await answering(401, "Client must be authenticated")).toEqual({ ok: false, failure: { kind: "signed-out" } });
		expect(await answering(403, '{"errorMessages":["No permission"]}')).toEqual({ ok: false, failure: { kind: "forbidden", line: "No permission" } });
		expect(await answering(500, "<html>")).toEqual({ ok: false, failure: { kind: "failed", line: "/rest/api/3/myself answered 500" } });
		expect(await answering(200, "<html>")).toEqual({ ok: false, failure: { kind: "failed", line: "/rest/api/3/myself did not answer the JSON read" } });

		const throwing = (message: string, code: string | number) =>
			jiraOf(async () => {
				throw new TypeError("fetch failed", { cause: Object.assign(new Error(message), { code }) });
			}).read();

		expect(await throwing("getaddrinfo ENOTFOUND", "ENOTFOUND")).toEqual({ ok: false, failure: { kind: "unreachable", line: "acme.atlassian.net: getaddrinfo ENOTFOUND" } });
		expect(await throwing("", "ECONNREFUSED")).toEqual({ ok: false, failure: { kind: "unreachable", line: "acme.atlassian.net: ECONNREFUSED" } });
		expect(await throwing("Request was cancelled.", 0)).toEqual({ ok: false, failure: { kind: "unreachable", line: "acme.atlassian.net: Request was cancelled." } });
		expect(await throwing("self-signed certificate in certificate chain", "SELF_SIGNED_CERT_IN_CHAIN")).toEqual({ ok: false, failure: { kind: "untrusted", line: "acme.atlassian.net: self-signed certificate in certificate chain" } });
	});
});

describe("JR2", () => {
	const lone = (panel: Panel): string => {
		expect(Object.values(panel.elements).map((element) => element.kind).toSorted()).toEqual(["stack", "text"]);

		return el(panel, "line", "text").text;
	};

	it("jr2_a_missing_setting_or_refused_token_shows_one_row", () => {
		const unset = lone(panelOf({ failure: { kind: "unset", missing: ["site", "apiToken"] } }));

		expect(unset).toContain("site, API token");
		expect(unset).toContain("Settings");
		expect(lone(panelOf({ failure: { kind: "signed-out" } }))).toContain("Settings");
	});

	it("jr2_a_failed_call_shows_its_line", () => {
		for (const kind of ["forbidden", "unreachable", "untrusted", "failed"] as const) expect(lone(panelOf({ failure: { kind, line: "boom" } }))).toContain("boom");
	});
});

describe("JR23", () => {
	const tickets = (count: number, prefix: string): Raw[] => Array.from({ length: count }, (_, index) => raw(`${prefix}-${index + 1}`, "To Do", "new"));

	it("jr23_every_page_of_the_sprint_and_backlog_is_read", async () => {
		const read = await readOf({ sprints: [{ ...SPRINT, tickets: tickets(58, "A") }], backlog: tickets(370, "B") });

		expect(read.sprint?.tickets.map((ticket) => ticket.key)).toEqual(tickets(58, "A").map((ticket) => ticket.key));
		expect(read.backlog.map((ticket) => ticket.key)).toEqual(tickets(370, "B").map((ticket) => ticket.key));
	});

	it("jr23_the_panel_holds_every_sprint_card_and_counts_the_backlog_left_out", async () => {
		const panel = await panelFor({ sprints: [{ ...SPRINT, tickets: tickets(58, "A") }], backlog: tickets(370, "B") }, "all");
		const rows = Object.values(panel.elements).filter((element) => element.kind === "wait-row").length;

		expect(Object.values(panel.elements).filter((element) => element.kind === "card")).toHaveLength(58);
		expect(Object.keys(panel.elements).length).toBeLessThanOrEqual(500);
		expect(rows).toBeGreaterThan(20);
		expect(textOf(panel)).toContain(`${370 - rows} more in Jira`);
	});

	it("jr23_ten_agents_still_fit_a_panel", async () => {
		const read = await readOf({ sprints: [{ ...SPRINT, tickets: tickets(58, "A") }], backlog: tickets(370, "B") });
		const agents = Array.from({ length: 10 }, (_, index) => ({ id: `ag${index}`, name: `Agent ${index}`, state: "waiting", branch: `b-${index}` }));
		const panel = panelOf({ read, filter: "all", linked: {}, ticked: new Set(), agents });

		expect(Object.values(panel.elements).filter((element) => element.kind === "card")).toHaveLength(58);
		expect(Object.keys(panel.elements).length).toBeLessThanOrEqual(500);
	});

	it("jr23_a_long_summary_is_cut_to_what_a_panel_holds", async () => {
		const long = "x".repeat(255);
		const panel = await panelFor({ sprints: [{ ...SPRINT, tickets: [raw("A-1", "To Do", "new", { summary: long })] }], backlog: [raw("B-1", "To Do", "new", { summary: long })] });

		expect(el(panel, "card-A-1", "card").title).toHaveLength(200);
		expect(el(panel, "row-B-1", "wait-row").title).toHaveLength(200);
	});

	it("jr23_the_projects_own_sprint_board_is_read", async () => {
		const boards = [{ ...BOARD, id: 10, type: "kanban" }, { ...BOARD, id: 11, type: "scrum", location: { projectId: 901, projectKey: "Z" } }, BOARD];

		expect((await readOf({ boards })).sprint?.name).toBe("Sprint 7");
		expect(await jiraOf(serve({ boards: [] })).read()).toEqual({ ok: false, failure: { kind: "failed", line: "A has no board with sprints" } });
	});

	it("jr23_no_active_sprint_still_shows_the_backlog", async () => {
		const panel = await panelFor({ sprints: [] });

		expect(el(panel, "head", "heading").text).toBe("No active sprint");
		expect(panel.elements["row-B-1"]).toBeDefined();
	});
});

describe("JR24", () => {
	const scoped = (id: string, project: string) => ({ id, name: "Story Points", custom: true, scope: { type: "PROJECT", project: { id: project } } });
	const none = { configuration: { id: 12 } };
	const pointsOf = async (over: Partial<Site>) => (await readOf({ ...none, ...over })).sprint?.tickets[0]?.points;

	it("jr24_points_come_from_the_board_then_the_project_then_the_site", async () => {
		const site = { id: "customfield_3", name: "Story point estimate", custom: true };
		const fields = [scoped("customfield_1", "777"), site, scoped("customfield_2", "900")];

		expect((await readOf({ fields: [] })).sprint?.tickets[0]?.points).toBe(2);
		expect(await pointsOf({ fields, pointsField: "customfield_2" })).toBe(2);
		expect(await pointsOf({ fields: fields.slice(0, 2), pointsField: "customfield_3" })).toBe(2);
		expect(await pointsOf({ fields: fields.slice(0, 1), pointsField: "customfield_1" })).toBeNull();
	});

	it("jr24_no_points_field_still_draws_the_board", async () => {
		const panel = await panelFor({ ...none, fields: [] }, "all");

		expect(columnOf(panel, "A-1")).toBe("To do");
		expect(el(panel, "card-A-1", "card").slots[3]).toEqual({ text: "" });
	});

	it("jr24_a_failed_field_read_draws_the_board_and_is_tried_again", async () => {
		const good = serve({ ...none, fields: [{ id: POINTS, name: "Story Points" }] });
		let down = true;
		const jira = jiraOf(async (url, init) => (down && url.includes("/rest/api/3/field") ? new Response("", { status: 503 }) : good(url, init)));
		const first = await jira.read();

		down = false;

		const second = await jira.read();

		expect(first.ok && first.value.sprint?.tickets[0]?.points).toBeNull();
		expect(second.ok && second.value.sprint?.tickets[0]?.points).toBe(2);
	});
});

describe("JR3", () => {
	it("jr3_tickets_sit_in_columns_by_status_category", async () => {
		const panel = await panelFor({}, "all");

		expect(el(panel, "board", "columns").columns.map((column) => column.title)).toEqual(["To do", "In progress", "In review"]);
		expect(columnOf(panel, "A-1")).toBe("To do");
		expect(columnOf(panel, "A-2")).toBe("In progress");
	});

	it("jr3_a_review_named_status_sits_in_review", async () => {
		const panel = await panelFor({}, "all");

		expect(columnOf(panel, "A-3")).toBe("In review");
		expect(columnOf(panel, "A-4")).toBe("In review");
	});

	it("jr3_done_is_a_count_not_cards", async () => {
		const panel = await panelFor({}, "all");

		expect(panel.elements["card-A-5"]).toBeUndefined();
		expect(textOf(panel)).toContain("1 done");
	});
});

describe("JR4", () => {
	it("jr4_the_header_shows_name_end_and_points", async () => {
		expect(el(await panelFor(), "head", "heading").text).toBe("Sprint 7 · ends 2026-12-30 · 13 pts");
	});
});

describe("JR5", () => {
	it("jr5_a_card_has_title_then_six_slots_in_order", async () => {
		const panel = panelOf({ read: await readOf(), filter: "all", linked: { "A-2": { name: "Ada", state: "waiting" } }, ticked: new Set() });
		const card = el(panel, "card-A-2", "card");

		expect(card.title).toBe("Do A-2");
		expect(card.slots).toEqual([{ text: "Doing" }, { text: "A-2" }, { text: "Ada" }, { text: "2" }, { text: "Mo" }, { chip: "card-A-2-dot" }]);
		expect(el(panel, "card-A-2-dot", "chip").text).toBe("waiting");
		expect(el(panel, "card-A-3", "card").slots).toEqual([{ text: "Code Review" }, { text: "A-3" }, { text: "" }, { text: "2" }, { text: "" }, { text: "" }]);
	});

	it("jr5_a_change_repaints_one_slot", async () => {
		const before = await panelFor({}, "all");
		const moved = { ...SPRINT, tickets: SPRINT.tickets.map((ticket) => (ticket.key === "A-2" ? { ...ticket, points: 5 } : ticket)) };
		const after = await panelFor({ sprints: [moved] }, "all");
		const changed = Object.keys(after.elements).filter((id) => !isDeepStrictEqual(after.elements[id], before.elements[id]));

		expect(Object.keys(after.elements).toSorted()).toEqual(Object.keys(before.elements).toSorted());
		expect(changed.toSorted()).toEqual(["card-A-2", "head"]);
	});
});

describe("JR6", () => {
	it("jr6_the_default_shows_mine_and_unassigned", async () => {
		const panel = await panelFor();

		expect(Object.keys(panel.elements).filter((id) => /^card-[A-Z]-\d$/.test(id)).toSorted()).toEqual(["card-A-1", "card-A-2", "card-A-3", "card-A-4"]);
		expect(textOf(panel)).toContain("1 hidden");
	});

	it("jr6_all_shows_every_sprint_ticket", async () => {
		const panel = await panelFor({}, "all");

		expect(panel.elements["card-A-6"]).toBeDefined();
		expect(textOf(panel).some((text) => text.includes("hidden"))).toBe(false);
	});

	it("jr6_the_filter_survives_a_restart", async () => {
		const kept: Kept = { filter: null, links: {} };
		const shown: Panel[] = [];
		const host = (): Host => ({ jira: jiraOf(serve()), show: async (panel) => void shown.push(panel), agents: async () => [], ...memory(kept) });
		const first = createBoard(host());

		await first.select(true);
		await first.filter("all");

		const second = createBoard(host());

		await second.select(true);

		expect(last(shown).elements["card-A-6"]).toBeDefined();
	});
});

describe("JR7", () => {
	it("jr7_the_backlog_is_one_row_per_ticket", async () => {
		const panel = await panelFor();
		const row = el(panel, "row-B-1", "wait-row");

		expect(row.title).toBe("B-1 Do B-1");
		expect(row.children.map((id) => panel.elements[id]?.kind)).toEqual(["text", "button"]);
		expect(el(panel, "row-B-2-meta", "text").text).toBe(" ·  · Mo");
		expect(el(panel, "row-B-1-meta", "text").text).toBe(" · 2 · ");
	});

	it("jr7_a_sprinted_ticket_is_not_backlog", async () => {
		expect(Object.keys((await panelFor()).elements).filter((id) => id.startsWith("row-A-"))).toEqual([]);
	});
});

describe("JR8", () => {
	const kept = (links: Record<string, string>, agents: { id: string; name: string; state: string }[]) => {
		const store: Kept = { filter: null, links };
		const shown: Panel[] = [];
		const board = createBoard({ jira: jiraOf(serve()), show: async (panel) => void shown.push(panel), agents: async () => agents, ...memory(store) });

		return { board, store, shown };
	};

	it("jr8_a_linked_agent_shows_on_its_ticket", async () => {
		const { board, shown } = kept({ "A-2": "ag1", "B-1": "ag1" }, [{ id: "ag1", name: "Ada", state: "waiting" }]);

		await board.select(true);

		const panel = last(shown);

		expect(el(panel, "card-A-2", "card").slots[2]).toEqual({ text: "Ada" });
		expect(el(panel, "card-A-2-dot", "chip").text).toBe("waiting");
		expect(el(panel, "row-B-1-meta", "text").text).toContain("Ada");
		expect(panel.elements["row-B-1-dot"]?.kind).toBe("chip");
	});

	it("jr8_a_gone_agent_drops_its_link", async () => {
		const { board, store, shown } = kept({ "A-2": "ag1", "A-1": "ag2" }, [{ id: "ag2", name: "Bo", state: "done" }]);

		await board.select(true);

		expect(store.links).toEqual({ "A-1": "ag2" });
		expect(last(shown).elements["card-A-2-dot"]).toBeUndefined();
	});
});

describe("JR9", () => {
	const setup = () => {
		vi.useFakeTimers();

		const send = serve();
		const shown: Panel[] = [];
		const board = createBoard({ jira: jiraOf(send), show: async (panel) => void shown.push(panel), agents: async () => [], ...memory() });

		return { send, shown, board };
	};

	it("jr9_selecting_the_mode_reads_once", async () => {
		const { send, shown, board } = setup();

		await board.select(true);
		await board.select(true);

		expect(readsOf(send.calls)).toBe(1);
		expect(shown).toHaveLength(1);
	});

	it("jr9_a_timer_reads_while_selected", async () => {
		const { send, shown, board } = setup();

		await board.select(true);
		await vi.advanceTimersByTimeAsync(60_000);

		expect(readsOf(send.calls)).toBe(2);
		expect(shown).toHaveLength(2);
		expect(shown[1]).toEqual(shown[0]);
	});

	it("jr9_nothing_is_read_while_unselected", async () => {
		const { send, board } = setup();

		await vi.advanceTimersByTimeAsync(180_000);
		await board.select(true);
		await board.select(false);
		await vi.advanceTimersByTimeAsync(180_000);

		expect(readsOf(send.calls)).toBe(1);
	});

	it("jr9_a_refresh_raises_nothing", async () => {
		const { shown, board } = setup();
		const noise = [vi.spyOn(console, "log"), vi.spyOn(console, "error"), vi.spyOn(console, "warn")];

		await board.select(true);
		await vi.advanceTimersByTimeAsync(60_000);

		expect(noise.flatMap((spy) => spy.mock.calls)).toEqual([]);
		expect(shown.every((panel) => Object.values(panel.elements).every((element) => element.kind !== "chip" || element.tone !== "fault"))).toBe(true);
	});

	it("jr9_reselecting_during_a_read_reads_again", async () => {
		const release: (() => void)[] = [];
		let held = true;
		let reads = 0;
		const shown: Panel[] = [];
		const read = await readOf();

		const jira: Jira = {
			...jiraOf(serve()),
			read: async () => {
				const name = `Sprint ${7 + reads++}`;

				if (held) await new Promise<void>((resolve) => release.push(resolve));

				return { ok: true, value: { ...read, sprint: read.sprint && { ...read.sprint, name } } };
			},
		};

		const board = createBoard({ jira, show: async (panel) => void shown.push(panel), agents: async () => [], ...memory() });
		const first = board.select(true);

		await board.select(false);
		await board.select(true);

		held = false;
		release.forEach((resolve) => resolve());
		await first;
		await board.select(false);

		expect(reads).toBe(2);
		expect(textOf(last(shown)).join()).toContain("Sprint 8");
	});
});

const writing = (fail: string | null = null): Send & { calls: string[] } => {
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

const flat = (items: readonly MenuItem[] | null | undefined): MenuItem[] => (items ?? []).flatMap((item) => (item.kind === "submenu" ? [item, ...flat(item.items)] : [item]));

const menuOf = (panel: Panel, id: string): MenuItem[] => {
	const found = panel.elements[id];

	if (found === undefined || (found.kind !== "card" && found.kind !== "wait-row")) throw new Error(`${id} has no menu`);

	return found.menu ?? [];
};

const labels = (items: readonly MenuItem[]): string[] => items.map((item) => (item.kind === "separator" ? "-" : item.label));

const actionOf = (items: readonly MenuItem[], label: string) => {
	const found = flat(items).find((item) => item.kind === "action" && item.label === label);

	if (found === undefined || found.kind !== "action") throw new Error(`no ${label}`);

	return found.action;
};

const driven = (exec: Send, over: Partial<Host> = {}) => {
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

describe("JR10", () => {
	it("jr10_choosing_a_status_moves_the_ticket", async () => {
		const exec = writing();
		const { board, shown } = driven(exec);

		await board.select(true);
		await board.move("A-1", "Doing");

		expect(exec.calls).toContain("move A-1 Doing");
		expect(shown).toHaveLength(2);
	});

	it("jr10_a_failed_move_leaves_the_card", async () => {
		const { board, shown } = driven(writing("move"));

		await board.select(true);
		await board.move("A-1", "Doing");

		const panel = last(shown);

		expect(columnOf(panel, "A-1")).toBe("To do");
		expect(textOf(panel)).toContain("Jira could not be read: boom: no such transition");
	});
});

describe("JR11", () => {
	it("jr11_a_move_with_no_transition_names_the_options", async () => {
		const reply = await jiraOf(writing()).move("A-1", "Nowhere");

		expect(reply).toEqual({ ok: false, failure: { kind: "failed", line: "A-1 cannot move to Nowhere; it can move to Doing, To Do, Code Review, Verify, Done" } });
	});

	it("jr11_move_to_lists_the_allowed_statuses", async () => {
		const items = menuOf(await panelFor({}, "all"), "card-A-2");
		const moves = flat(items).find((item) => item.kind === "submenu" && item.label === "Move to");

		expect(moves?.kind === "submenu" ? labels(moves.items) : []).toEqual(["To Do", "Code Review", "Verify", "Done"]);
	});

	it("jr11_move_to_reads_no_transitions_until_the_move", async () => {
		const send = serve();
		const read = await jiraOf(send).read();

		if (!read.ok) throw new Error(JSON.stringify(read.failure));

		menuOf(panelOf({ read: read.value, filter: "all", linked: {}, ticked: new Set() }), "card-A-2");

		expect(send.calls.filter(({ url }) => url.pathname.endsWith("/transitions"))).toEqual([]);

		const exec = writing();

		await jiraOf(exec).move("B-1", "Doing");

		expect(exec.calls).toEqual(["move B-1 Doing"]);
	});

	it("jr11_move_to_moves_the_ticket", async () => {
		const panel = await panelFor();
		const action = actionOf(menuOf(panel, "row-B-1"), "Doing");

		expect(action).toMatchObject({ name: "jira.move", args: { key: "B-1", status: "Doing" } });

		const exec = writing();
		const { board } = driven(exec);

		await board.select(true);
		await board.move("B-1", "Doing");

		expect(exec.calls).toContain("move B-1 Doing");
	});
});

describe("JR12", () => {
	it("jr12_ticked_rows_join_the_sprint", async () => {
		const exec = writing();
		const { board, shown } = driven(exec);

		await board.select(true);
		await board.tick("B-1");
		await board.tick("B-2");

		const button = el(last(shown), "add-ticked", "button");

		expect(button.action.args).toEqual({ keys: ["B-1", "B-2"] });

		await board.add(["B-1", "B-2"]);

		expect(exec.calls.filter((call) => call.startsWith("add"))).toEqual(["add B-1,B-2"]);
		expect(last(shown).elements["add-ticked"]).toBeUndefined();
	});

	it("jr12_the_menu_adds_one_row", async () => {
		expect(actionOf(menuOf(await panelFor(), "row-B-2"), "Add to sprint")).toMatchObject({ name: "jira.add", args: { keys: ["B-2"] } });
	});

	it("jr12_no_active_sprint_offers_no_add_to_sprint", async () => {
		const read = await readOf({ sprints: [] });
		const panel = panelOf({ read, filter: "all", linked: {}, ticked: new Set(["B-1"]) });

		expect(labels(menuOf(panel, "row-B-1"))).not.toContain("Add to sprint");
		expect(panel.elements["add-ticked"]).toBeUndefined();
	});

	it("jr12_a_board_card_has_no_add_to_sprint", async () => {
		expect(labels(menuOf(await panelFor(), "card-A-1"))).not.toContain("Add to sprint");
	});
});

describe("JR13", () => {
	const panelWith = async (): Promise<Panel> => {
		return panelOf({ read: await readOf(), filter: "all", linked: {}, ticked: new Set(), agents: [{ id: "ag1", name: "Ada", state: "waiting", branch: "a-9-x" }] });
	};

	it("jr13_the_menu_holds_the_five_entries_in_order", async () => {
		const panel = await panelWith();

		expect(labels(menuOf(panel, "row-B-1"))).toEqual(["Start an Agent to deliver", "Send to an Agent", "Move to", "Add to sprint", "Open in Jira"]);
		expect(labels(menuOf(panel, "card-A-1"))).toEqual(["Start an Agent to deliver", "Send to an Agent", "Move to", "Open in Jira"]);
	});

	it("jr13_send_to_lists_this_projects_live_agents_with_state", async () => {
		const send = menuOf(await panelWith(), "card-A-1").find((item) => item.kind === "submenu" && item.label === "Send to an Agent");

		expect(send?.kind === "submenu" ? labels(send.items) : []).toEqual(["Ada · waiting"]);
	});

	it("jr13_enter_starts_an_agent", async () => {
		const first = menuOf(await panelWith(), "card-A-1")[0];

		expect(first?.kind === "action" ? first.action.sheet : undefined).toBe("start-A-1");
	});

	it("jr13_open_in_jira_writes_nothing", async () => {
		const exec = writing();
		const { board, opened } = driven(exec);

		await board.select(true);

		const before = exec.calls.length;

		await board.open("A-1");

		expect(opened).toEqual(["https://acme.atlassian.net/browse/A-1"]);
		expect(exec.calls).toHaveLength(before);
	});
});

describe("JR14", () => {
	it("jr14_the_start_sheet_is_filled", async () => {
		const panel = await panelFor({ sprints: [{ ...SPRINT, tickets: [raw("A-1", "To Do", "new", { summary: "Fix the login flow now please" })] }] }, "all");
		const sheet = el(panel, "start-A-1", "sheet");
		const values = sheet.fields.map((id) => el(panel, id, "input").value);

		expect(values[0]).toBe("A-1 Fix the login flow");
		expect(values[1]).toBe("a-1-fix-the-login-flow-now-please");
		expect(values[2]).toContain("A-1");
			});

	it("jr14_nothing_starts_until_send", async () => {
		const { board, spawned } = driven(writing());

		await board.select(true);

		expect(spawned).toEqual([]);
	});

	it("jr14_send_starts_the_agent_with_the_edited_values", async () => {
		const { board, spawned, store } = driven(writing());

		await board.select(true);
		await board.start("A-2", { name: "Mine", branch: "mine-1", prompt: "go" });

		expect(spawned).toEqual([{ name: "Mine", branch: "mine-1", prompt: "go" }]);
		expect(store.links).toEqual({ "A-2": "ag1" });
	});
});

describe("JR15", () => {
	it("jr15_the_send_sheet_is_filled", async () => {
		const panel = panelOf({ read: await readOf(), filter: "all", linked: {}, ticked: new Set(), agents: [{ id: "ag1", name: "Ada", state: "waiting", branch: "a-9-x" }] });
		const sheet = el(panel, "send-A-1-ag1", "sheet");

		expect(sheet.fields.map((id) => el(panel, id, "input").value)).toEqual(["Ada", "a-9-x", expect.stringContaining("A-1")]);
	});

	it("jr15_nothing_is_sent_until_send", async () => {
		const { board, sent } = driven(writing());

		await board.select(true);

		expect(sent).toEqual([]);
	});

	it("jr15_send_delivers_the_edited_message", async () => {
		const { board, sent, store } = driven(writing());

		await board.select(true);
		await board.send("A-2", "ag1", { message: "hello" });

		expect(sent).toEqual([{ agent: "ag1", body: "hello" }]);
		expect(store.links).toEqual({ "A-2": "ag1" });
	});

	it("jr15_sending_moves_todo_to_in_progress", async () => {
		const exec = writing();
		const { board } = driven(exec);

		await board.select(true);
		await board.send("A-1", "ag1", {});
		await board.start("B-1", {});

		expect(exec.calls).toContain("move A-1 Doing");
		expect(exec.calls).toContain("move B-1 Doing");
	});

	it("jr15_sending_leaves_other_statuses", async () => {
		const exec = writing();
		const { board } = driven(exec);

		await board.select(true);
		await board.send("A-2", "ag1", {});
		await board.start("A-3", {});

		expect(exec.calls.filter((call) => call.startsWith("move"))).toEqual([]);
	});
});

describe("JR26", () => {
	const onlyDone = (exec: Send & { calls: string[] }): Send => async (to, init) => {
		const url = new URL(to);

		if (url.pathname.endsWith('/transitions') && init.method !== "POST") return Response.json({ transitions: [{ id: "t-Done", name: "Go Done", to: { name: "Done", statusCategory: { key: "done" } } }] });

		return exec(to, init);
	};

	it("jr26_the_board_names_a_drop_action", async () => {
		expect(el(await panelFor(), "board", "columns").drop).toEqual({ name: "jira.drop", args: {} });
	});

	it("jr26_a_drop_moves_the_ticket_once", async () => {
		const exec = writing();
		const { board } = driven(exec);

		await board.select(true);
		await board.drop("card-A-1", "progress");
		await board.drop("card-A-1", "review");

		expect(exec.calls.filter((call) => call.startsWith("move"))).toEqual(["move A-1 Doing", "move A-1 Code Review"]);
	});

	it("jr26_a_drop_arrives_as_the_extensions_click", async () => {
		type Dollar = Parameters<typeof register>[2];

		type Hook = (dollar: Dollar, frame: { action: string; args: { selected: boolean; card?: string; column?: string } }) => Promise<void>;

		const exec = writing();
		const $: Dollar = { settings: { get: async () => ({ site: ACCESS.site, email: ACCESS.email, projectKey: ACCESS.projectKey }), secret: async () => ACCESS.apiToken }, store: { get: async () => null, set: async () => ({}) }, rail: { tree: async () => [] }, agents: { spawn: async () => ({ id: "new" }) }, messages: { send: async () => ({}) }, daemon: { ping: async () => ({ project: "/p" }) } };
		const hooks = new Map<string, Hook>();
		const on = (event: string, spec: { name: string; label: string } | Hook, hook?: Hook) => ({ hooks: hooks.set(event, hook ?? ("label" in spec ? async () => {} : spec)) });

		vi.stubGlobal("fetch", exec);
		register(Object.assign(on, { show: async () => {} }), null, $);
		await hooks.get("action")?.($, { action: "", args: { selected: true } });
		await hooks.get("click")?.($, { action: "jira.drop", args: { selected: true, card: "card-A-1", column: "progress" } });

		expect(exec.calls.filter((call) => call.startsWith("move"))).toEqual(["move A-1 Doing"]);
	});

	it("jr26_a_failed_drop_returns_the_card_and_says_failed", async () => {
		const { board, shown } = driven(writing("move"));

		await board.select(true);
		await board.drop("card-A-1", "progress");

		const panel = last(shown);

		expect(columnOf(panel, "A-1")).toBe("To do");
		expect(textOf(panel).join()).toContain("boom: no such transition");
	});

	it("jr26_a_drop_no_transition_allows_names_the_options", async () => {
		const { board, shown } = driven(onlyDone(writing()));

		await board.select(true);
		await board.drop("card-A-1", "progress");

		const panel = last(shown);

		expect(columnOf(panel, "A-1")).toBe("To do");
		expect(textOf(panel).join()).toContain("A-1 cannot move to In progress; it can move to Done");
	});

	it("jr26_a_drop_on_the_own_column_sends_nothing", async () => {
		const exec = writing();
		const { board } = driven(exec);

		await board.select(true);
		await board.drop("card-A-1", "todo");

		expect(exec.calls.filter((call) => call.startsWith("move"))).toEqual([]);
	});

	it("jr26_no_read_of_transitions_before_the_drop", async () => {
		const asked: string[] = [];
		const exec = writing();
		const { board } = driven(async (to, init) => (asked.push(new URL(to).pathname), exec(to, init)));

		await board.select(true);
		await board.filter("all");

		expect(asked.filter((path) => path.includes("transitions"))).toEqual([]);
	});
});
