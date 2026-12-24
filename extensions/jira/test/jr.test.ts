import { readFileSync } from "node:fs";
import { isDeepStrictEqual } from "node:util";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createBoard, type Host } from "../src/board.ts";
import { register } from "../src/index.ts";
import type { MenuItem } from "../../../packages/contracts/generated/extension_board/MenuItem";
import { panelOf } from "../src/panel.ts";
import type { Said } from "../src/pull.ts";
import { type Access, createJira, type Jira, type Send } from "../src/rest.ts";
import type { Element } from "../../../packages/contracts/generated/extension/Element";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { environment } from "../stand-in/environment.ts";
import { ACCESS, BOARD, columnOf, driven, el, jiraOf, type Kept, last, memory, panelFor, POINTS, type Raw, raw, readOf, readsOf, serve, type Site, SPRINT, textOf, TODOS, writing } from "./site.ts";

afterEach(() => {
	vi.restoreAllMocks();
	vi.useRealTimers();
	vi.unstubAllGlobals();
});

const bundled = (settings: Partial<Access>, send: Send = serve()) => {
	type Dollar = Parameters<typeof register>[2];

	type Selected = (dollar: Dollar, request: { args: { selected: boolean } }) => Promise<Said | void>;

	const { apiToken, ...rest } = { ...ACCESS, ...settings };
	const shown: Panel[] = [];
	const specs: { name: string; args?: unknown }[] = [];
	const hooks: Selected[] = [];
	const $: Dollar = { settings: { get: async () => rest, secret: async () => apiToken }, store: { get: async () => null, set: async () => ({}) }, rail: { tree: async () => [] }, agents: { spawn: async () => ({ id: "new" }), worktreeState: async () => ({}) }, todos: TODOS, messages: { send: async () => ({}) }, daemon: { ping: async () => ({ project: "/p" }) } };

	const on = (_event: string, spec: { name: string; args?: unknown } | Selected | ((dollar: Dollar, frame: { action: string; args: object }) => Promise<Said | void>), hook?: Selected) => {
		if (hook !== undefined && "name" in spec) specs.push(spec);

		return hook === undefined ? {} : { hooks: hooks.push(hook) };
	};

	vi.stubGlobal("fetch", send);
	register(Object.assign(on, { show: async (panel: Panel) => void shown.push(panel) }), null, $);

	return { shown, specs, select: (selected: boolean) => hooks[0]?.($, { args: { selected } }) };
};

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

		expect(kept).toHaveLength(4);
		expect(seen).not.toContain("s3cret-token");
		expect(seen).not.toContain(btoa("mo@acme.test:s3cret-token"));
	});

	it("jr1_the_token_is_read_only_when_jira_is_read", async () => {
		type Dollar = Parameters<typeof register>[2];

		type Selected = (dollar: Dollar, request: { args: { selected: boolean } }) => Promise<Said | void>;

		const send = serve();
		const secret = vi.fn(async () => ACCESS.apiToken);
		const { apiToken: _, ...settings } = ACCESS;
		const $: Dollar = { settings: { get: async () => settings, secret }, store: { get: async () => null, set: async () => ({}) }, rail: { tree: async () => [] }, agents: { spawn: async () => ({ id: "new" }), worktreeState: async () => ({}) }, todos: TODOS, messages: { send: async () => ({}) }, daemon: { ping: async () => ({ project: "/p" }) } };
		const hooks: Selected[] = [];
		const on = (_event: string, _spec: { name: string } | Selected | ((dollar: Dollar, frame: { action: string; args: object }) => Promise<Said | void>), hook?: Selected) => (hook === undefined ? {} : { hooks: hooks.push(hook) });

		vi.stubGlobal("fetch", send);
		register(Object.assign(on, { show: async () => {} }), null, $);
		expect(secret).not.toHaveBeenCalled();

		for (const selected of [true, false]) await hooks[0]?.($, { args: { selected } });

		expect(secret).toHaveBeenCalledWith({ name: "apiToken" });
		expect(new Headers(send.calls[0]?.init.headers).get("authorization")).toBe(`Basic ${btoa("mo@acme.test:s3cret-token")}`);
	});

	it("jr27_selected_declares_its_boolean_argument", () => {
		expect(bundled({}).specs).toContainEqual(expect.objectContaining({ name: "jira.selected", args: [{ key: "selected", type: "boolean", required: true }] }));
	});

	it("jr27_the_first_selection_shows_a_panel", async () => {
		const ready = bundled({});

		await ready.select(true);
		expect(ready.shown).toHaveLength(2);
		expect(JSON.stringify(last(ready.shown))).toContain("A-1");

		const unset = bundled({ site: "" });

		await unset.select(true);
		expect(unset.shown).toHaveLength(2);
		expect(JSON.stringify(last(unset.shown))).toContain("site");
	});

	it("jr33_the_panel_says_it_is_reading_while_jira_has_not_answered", async () => {
		let answer = (): void => undefined;

		const answered = new Promise<void>((resolve) => {
			answer = resolve;
		});

		const site = serve();

		const slow = bundled({}, async (url, init) => {
			await answered;

			return site(url, init);
		});

		const selecting = slow.select(true);

		await vi.waitFor(() => expect(slow.shown.map(textOf)).toEqual([["Reading Jira…"]]));
		answer();
		await selecting;
		expect(JSON.stringify(last(slow.shown))).toContain("A-1");

		await slow.select(false);
		await slow.select(true);
		expect(slow.shown.map(textOf).filter((lines) => lines.includes("Reading Jira…"))).toHaveLength(1);
	});

	it("jr34_no_call_goes_to_an_address_atlassian_is_ending", async () => {
		const send = serve();

		await jiraOf(send).read();
		expect(send.calls.map(({ url }) => url.pathname).filter((path) => /^\/rest\/agile\/.*\/(backlog|issue)$/.test(path))).toEqual([]);
	});

	it("jr35_more_than_50_tickets_are_added_50_at_a_time", async () => {
		const added: string[][] = [];
		const site = serve();

		const jira = jiraOf(async (url, init) => {
			if (init.method !== "POST") return site(url, init);

			added.push(JSON.parse(String(init.body)).issues);

			return new Response(null, { status: 204 });
		});

		const keys = Array.from({ length: 120 }, (_, index) => `A-${index}`);

		expect(await jira.add(keys)).toEqual({ ok: true, value: null });
		expect(added.map((each) => each.length)).toEqual([50, 50, 20]);
		expect(added.flat()).toEqual(keys);
	});

	it("jr36_a_changed_setting_is_used_by_the_next_read", async () => {
		let access = ACCESS;
		const send = serve();
		const jira = createJira(async () => access, send);

		expect((await jira.read()).ok).toBe(true);
		access = { ...ACCESS, projectKey: "Z" };
		expect(await jira.read()).toEqual({ ok: false, failure: { kind: "failed", line: "Z has no board with sprints" } });
		access = ACCESS;
		expect((await jira.read()).ok).toBe(true);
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
		const over = { sprints: [{ ...SPRINT, tickets: tickets(58, "A") }], backlog: tickets(370, "B") };
		const board = await panelFor(over, "all");
		const panel = await panelFor(over, "all", "backlog");
		const rows = el(panel, "backlog", "list").children.length;

		expect(Object.values(board.elements).filter((element) => element.kind === "card")).toHaveLength(58);
		expect(Object.keys(board.elements).length).toBeLessThanOrEqual(500);
		expect(Object.keys(panel.elements).length).toBeLessThanOrEqual(500);
		expect(rows).toBeGreaterThan(80);
		expect(textOf(panel)).toContain(`${370 - rows} more in Jira`);
	});

	it("jr23_ten_agents_still_fit_a_panel", async () => {
		const read = await readOf({ sprints: [{ ...SPRINT, tickets: tickets(58, "A") }], backlog: tickets(370, "B") });
		const agents = Array.from({ length: 10 }, (_, index) => ({ id: `ag${index}`, name: `Agent ${index}`, state: "waiting", branch: `b-${index}` }));
		const panel = panelOf({ read, part: "board", filter: "all", linked: {}, ticked: new Set(), agents });

		expect(Object.values(panel.elements).filter((element) => element.kind === "card")).toHaveLength(58);
		expect(Object.keys(panel.elements).length).toBeLessThanOrEqual(500);
	});

	it("jr23_a_long_summary_is_cut_to_what_a_panel_holds", async () => {
		const long = "x".repeat(255);
		const over = { sprints: [{ ...SPRINT, tickets: [raw("A-1", "To Do", "new", { summary: long })] }], backlog: [raw("B-1", "To Do", "new", { summary: long })] };

		expect(el(await panelFor(over), "card-A-1", "card").title).toHaveLength(200);
		expect(el(await panelFor(over, "mine", "backlog"), "row-B-1", "list-row").title).toHaveLength(200);
	});

	it("jr23_the_projects_own_sprint_board_is_read", async () => {
		const boards = [{ ...BOARD, id: 10, type: "kanban" }, { ...BOARD, id: 11, type: "scrum", location: { projectId: 901, projectKey: "Z" } }, BOARD];

		expect((await readOf({ boards })).sprint?.name).toBe("Sprint 7");
		expect(await jiraOf(serve({ boards: [] })).read()).toEqual({ ok: false, failure: { kind: "failed", line: "A has no board with sprints" } });
	});

	it("jr23_no_active_sprint_still_shows_the_backlog", async () => {
		const panel = await panelFor({ sprints: [] });

		expect(el(panel, "head", "header").title).toBe("No active sprint");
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
		expect(el(panel, "card-A-1", "card").slots[3]?.text).toBe("");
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
		expect(el(panel, "board", "columns").aside).toEqual([{ count: 1, label: "done" }]);
	});
});

describe("JR4", () => {
	it("jr4_the_header_shows_name_end_and_points", async () => {
		expect(el(await panelFor(), "head", "header")).toEqual({ kind: "header", mark: "J", title: "Sprint 7", note: "ends Wed 30 Dec · 13 points", start: ["part"], end: ["filter", "refresh"] });
	});
});

describe("JR5", () => {
	it("jr5_a_card_has_title_then_six_slots_in_order", async () => {
		const panel = panelOf({ read: await readOf(), part: "board", filter: "all", linked: { "A-2": { name: "Ada", state: "waiting" } }, ticked: new Set() });
		const card = el(panel, "card-A-2", "card");

		expect(card.title).toBe("Do A-2");
		expect(card.slots).toEqual([
			{ text: "Doing", look: { kind: "stage", stage: "started" } },
			{ text: "A-2", look: { kind: "id" } },
			{ text: "▸ Ada" },
			{ text: "2", look: { kind: "pill" } },
			{ text: "Mo", look: { kind: "person", own: true } },
			{ text: "Agent waits on you", look: { kind: "dot", tone: "waiting" } },
		]);
		expect(el(panel, "card-A-3", "card").slots.map(({ text }) => text)).toEqual(["Code Review", "A-3", "", "2", "", ""]);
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
		expect(el(panel, "filter", "segments").value).toBe("filter-mine");
		expect(el(panel, "board", "columns").aside).toContainEqual({ count: 1, label: "teammates' tickets" });
	});

	it("jr6_all_shows_every_sprint_ticket", async () => {
		const panel = await panelFor({}, "all");

		expect(panel.elements["card-A-6"]).toBeDefined();
		expect(el(panel, "filter", "segments").value).toBe("filter-all");
		expect(el(panel, "board", "columns").aside).toHaveLength(1);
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
		const panel = await panelFor({}, "mine", "backlog");
		const row = el(panel, "row-B-1", "list-row");

		expect(el(panel, "backlog", "list").children).toEqual(["row-B-1", "row-B-2"]);
		expect([row.id, row.title]).toEqual(["B-1", "Do B-1"]);
		expect(row.tick).toEqual({ on: false, action: { name: "jira.tick", args: { key: "B-1" } } });
		expect(row.slots.map(({ text }) => text)).toEqual(["", "2", "", ""]);
		expect(el(panel, "row-B-2", "list-row").slots.map(({ text }) => text)).toEqual(["", "", "Mo", ""]);
	});

	it("jr7_a_sprinted_ticket_is_not_backlog", async () => {
		expect(Object.keys((await panelFor({}, "mine", "backlog")).elements).filter((id) => id.startsWith("row-A-"))).toEqual([]);
	});

	it("jr7_board_and_backlog_are_two_views", async () => {
		const { board, shown } = driven(writing());

		await board.select(true);
		expect([last(shown).elements.board?.kind, last(shown).elements.backlog]).toEqual(["columns", undefined]);
		await board.show("backlog");
		expect([last(shown).elements.board, last(shown).elements.backlog?.kind]).toEqual([undefined, "list"]);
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

		const waiting = { text: "Agent waits on you", look: { kind: "dot", tone: "waiting" } };

		expect(el(last(shown), "card-A-2", "card").slots.filter((_, index) => index === 2 || index === 5)).toEqual([{ text: "▸ Ada" }, waiting]);
		await board.show("backlog");
		expect(el(last(shown), "row-B-1", "list-row").slots.filter((_, index) => index === 0 || index === 3)).toEqual([{ text: "▸ Ada" }, waiting]);
	});

	it("jr8_a_gone_agent_drops_its_link", async () => {
		const { board, store, shown } = kept({ "A-2": "ag1", "A-1": "ag2" }, [{ id: "ag2", name: "Bo", state: "done" }]);

		await board.select(true);

		expect(store.links).toEqual({ "A-1": "ag2" });
		expect(el(last(shown), "card-A-2", "card").slots[2]).toEqual({ text: "" });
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
		expect(shown).toHaveLength(2);
	});

	it("jr9_a_timer_reads_while_selected", async () => {
		const { send, shown, board } = setup();

		await board.select(true);
		await vi.advanceTimersByTimeAsync(60_000);

		expect(readsOf(send.calls)).toBe(2);
		expect(shown).toHaveLength(3);
		expect(shown[2]).toEqual(shown[1]);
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
		expect(el(last(shown), "head", "header").title).toBe("Sprint 8");
	});
});

const flat = (items: readonly MenuItem[] | null | undefined): MenuItem[] => (items ?? []).flatMap((item) => (item.kind === "submenu" ? [item, ...flat(item.items)] : [item]));

const menuOf = (panel: Panel, id: string): MenuItem[] => {
	const found = panel.elements[id];

	if (found === undefined || (found.kind !== "card" && found.kind !== "list-row")) throw new Error(`${id} has no menu`);

	return found.menu ?? [];
};

const labels = (items: readonly MenuItem[]): string[] => items.map((item) => (item.kind === "separator" ? "-" : item.label));

const actionOf = (items: readonly MenuItem[], label: string) => {
	const found = flat(items).find((item) => item.kind === "action" && item.label === label);

	if (found === undefined || found.kind !== "action") throw new Error(`no ${label}`);

	return found.action;
};

describe("JR10", () => {
	it("jr10_choosing_a_status_moves_the_ticket", async () => {
		const exec = writing();
		const { board, shown } = driven(exec);

		await board.select(true);
		await board.move("A-1", "Doing");

		expect(exec.calls).toContain("move A-1 Doing");
		expect(shown).toHaveLength(3);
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

		expect(moves?.kind === "submenu" ? labels(moves.items) : []).toEqual(["To Do", "Doing", "Code Review", "Verify", "Done"]);
	});

	it("jr11_move_to_reads_no_transitions_until_the_move", async () => {
		const send = serve();
		const read = await jiraOf(send).read();

		if (!read.ok) throw new Error(JSON.stringify(read.failure));

		menuOf(panelOf({ read: read.value, part: "board", filter: "all", linked: {}, ticked: new Set() }), "card-A-2");

		expect(send.calls.filter(({ url }) => url.pathname.endsWith("/transitions"))).toEqual([]);

		const exec = writing();

		await jiraOf(exec).move("B-1", "Doing");

		expect(exec.calls).toEqual(["move B-1 Doing"]);
	});

	it("jr11_move_to_moves_the_ticket", async () => {
		const panel = await panelFor();
		const action = actionOf(menuOf(panel, "card-A-1"), "Doing");

		expect(action).toMatchObject({ name: "jira.move", args: { key: "A-1", status: "Doing" } });

		const exec = writing();
		const { board } = driven(exec);

		await board.select(true);
		await board.move("A-1", "Doing");

		expect(exec.calls).toContain("move A-1 Doing");
	});

	it("jr11_the_status_a_ticket_has_moves_nothing", async () => {
		const exec = writing();
		const { board } = driven(exec);

		await board.select(true);
		await board.move("A-2", "Doing");

		expect(exec.calls.filter((call) => call.startsWith("move"))).toEqual([]);
	});
});

describe("JR12", () => {
	it("jr12_ticked_rows_join_the_sprint", async () => {
		const exec = writing();
		const { board, shown } = driven(exec);

		await board.select(true);
		await board.show("backlog");
		await board.tick("B-1");
		await board.tick("B-2");

		const button = el(last(shown), "add-ticked", "button");

		expect(button.action.args).toEqual({ keys: ["B-1", "B-2"] });

		await board.add(["B-1", "B-2"]);

		expect(exec.calls.filter((call) => call.startsWith("add"))).toEqual(["add B-1,B-2"]);
		expect(last(shown).elements["add-ticked"]).toBeUndefined();
	});

	it("jr12_the_menu_adds_one_row", async () => {
		expect(actionOf(menuOf(await panelFor({}, "mine", "backlog"), "row-B-2"), "Add to Sprint 7")).toMatchObject({ name: "jira.add", args: { keys: ["B-2"] } });
	});

	it("jr12_no_active_sprint_offers_no_add_to_sprint", async () => {
		const read = await readOf({ sprints: [] });
		const panel = panelOf({ read, part: "backlog", filter: "all", linked: {}, ticked: new Set(["B-1"]) });

		expect(labels(menuOf(panel, "row-B-1")).filter((label) => label.startsWith("Add"))).toEqual([]);
		expect(panel.elements["add-ticked"]).toBeUndefined();
	});

	it("jr12_a_board_card_has_no_add_to_sprint", async () => {
		expect(labels(menuOf(await panelFor(), "card-A-1")).filter((label) => label.startsWith("Add"))).toEqual([]);
	});
});

describe("JR13", () => {
	const panelWith = async (part: "board" | "backlog" = "board"): Promise<Panel> => {
		return panelOf({ read: await readOf(), part, filter: "all", linked: {}, ticked: new Set(), agents: [{ id: "ag1", name: "Ada", state: "waiting", branch: "a-9-x" }] });
	};

	it("jr13_the_menu_holds_its_entries_in_order", async () => {
		expect(labels(menuOf(await panelWith("backlog"), "row-B-1"))).toEqual(["Start an Agent to deliver", "Send to an Agent", "-", "Add to Sprint 7", "Open in Jira"]);
		expect(labels(menuOf(await panelWith(), "card-A-1"))).toEqual(["Start an Agent to deliver", "Send to an Agent", "-", "Move to", "Open in Jira"]);
	});

	it("jr13_send_to_lists_this_projects_live_agents_with_state", async () => {
		const send = menuOf(await panelWith(), "card-A-1").find((item) => item.kind === "submenu" && item.label === "Send to an Agent");

		expect(send?.kind === "submenu" ? send.items : []).toEqual([expect.objectContaining({ label: "Ada", note: "waiting", mark: { kind: "dot", tone: "waiting" } })]);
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

		expect(values[0]).toBe("A-1 Fix the login");
		expect(values[1]).toBe("a-1-fix-the-login-flow-now-please");
		expect(values[2]).toMatch(/A-1.*move it to In progress, build it, and move it to In review/s);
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
		const panel = panelOf({ read: await readOf(), part: "board", filter: "all", linked: {}, ticked: new Set(), agents: [{ id: "ag1", name: "Ada", state: "waiting", branch: "a-9-x" }] });
		const sheet = el(panel, "send-A-1-ag1", "sheet");

		expect(sheet.fields.map((id) => el(panel, id, "input").value)).toEqual(["Ada · waiting", "a-9-x", expect.stringMatching(/A-1.*after your current work/s)]);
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

		type Hook = (dollar: Dollar, frame: never) => Promise<Said | void>;

		const exec = writing();
		const $: Dollar = { settings: { get: async () => ({ site: ACCESS.site, email: ACCESS.email, projectKey: ACCESS.projectKey }), secret: async () => ACCESS.apiToken }, store: { get: async () => null, set: async () => ({}) }, rail: { tree: async () => [] }, agents: { spawn: async () => ({ id: "new" }), worktreeState: async () => ({}) }, todos: TODOS, messages: { send: async () => ({}) }, daemon: { ping: async () => ({ project: "/p" }) } };
		const hooks = new Map<string, Hook>();
		const on = (event: string, spec: { name: string; label: string } | Hook, hook?: Hook) => ({ hooks: hooks.has(event) ? hooks : hooks.set(event, hook ?? ("label" in spec ? async () => {} : spec)) });

		vi.stubGlobal("fetch", exec);
		register(Object.assign(on, { show: async () => {} }), null, $);
		// SAFETY: the double stores every hook as taking `never`; each frame is the shape that hook reads.
		await hooks.get("action")?.($, { action: "", args: { selected: true } } as never);
		// SAFETY: as above, a click frame carries the action and args the click hook reads.
		await hooks.get("click")?.($, { action: "jira.drop", args: { selected: true, card: "card-A-1", column: "progress" } } as never);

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

describe("JR29", () => {
	const board = (host: Partial<Host>) => {
		const shown: Panel[] = [];

		return { shown, board: createBoard({ jira: jiraOf(serve()), show: async (panel) => void shown.push(panel), agents: async () => [], ...memory(), ...host }) };
	};

	const unhandled: Error[] = [];
	const catcher = (reason: Error) => void unhandled.push(reason);

	it("jr29_a_failed_first_read_leaves_the_process_running", async () => {
		const { board: b, shown } = board({ jira: { ...jiraOf(serve()), read: async () => Promise.reject(new Error("boom")) } });

		await expect(b.select(true)).rejects.toThrow("boom");
		expect(JSON.stringify(shown.at(-1))).toContain("boom");
		await b.select(false);
	});

	it("jr29_a_failed_timer_read_leaves_the_process_running", async () => {
		vi.useFakeTimers();
		process.on("unhandledRejection", catcher);

		let fail = false;
		const real = jiraOf(serve());
		const { board: b, shown } = board({ jira: { ...real, read: async () => (fail ? Promise.reject(new Error("tick")) : real.read()) } });

		await b.select(true);
		fail = true;
		await vi.advanceTimersByTimeAsync(60_000);
		process.off("unhandledRejection", catcher);

		expect(unhandled).toEqual([]);
		expect(JSON.stringify(shown.at(-1))).toContain("tick");
		await b.select(false);
	});

	it("jr29_a_failed_draw_after_a_read_shows_failed_and_leaves_the_process_running", async () => {
		let calls = 0;
		const { board: b, shown } = board({ agents: async () => (++calls === 1 ? Promise.reject(new Error("rail down")) : []) });

		await expect(b.select(true)).rejects.toThrow("rail down");
		expect(JSON.stringify(shown.at(-1))).toContain("rail down");
		await b.select(false);
	});

	it("jr29_selecting_the_bundled_mode_with_a_failing_read_leaves_no_unhandled_rejection", async () => {
		const ready = bundled({}, async () => {
			throw new Error("network down");
		});

		const seen: Error[] = [];
		const listen = (reason: Error) => void seen.push(reason);

		process.on("unhandledRejection", listen);
		await ready.select(true);
		await new Promise((resolve) => setImmediate(resolve));
		process.off("unhandledRejection", listen);

		expect(seen).toEqual([]);
		expect(JSON.stringify(ready.shown.at(-1))).toContain("network down");
		await ready.select(false);
	});

	it("jr29_the_next_read_runs_after_a_failure", async () => {
		let fail = true;
		const real = jiraOf(serve());
		const { board: b, shown } = board({ jira: { ...real, read: async () => (fail ? Promise.reject(new Error("once")) : real.read()) } });

		await expect(b.select(true)).rejects.toThrow("once");
		await b.select(false);
		fail = false;
		await b.select(true);
		expect(JSON.stringify(shown.at(-1))).toContain("A-1");
		await b.select(false);
	});

	it("jr29_a_synchronously_throwing_read_shows_its_line", async () => {
		const { board: b, shown } = board({ jira: { ...jiraOf(serve()), read: async () => { throw new Error("sync throw"); } } });

		await expect(b.select(true)).rejects.toThrow("sync throw");
		expect(JSON.stringify(shown.at(-1))).toContain("Jira could not be read: sync throw");
		await b.select(false);
	});
});
