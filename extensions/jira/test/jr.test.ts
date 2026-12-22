import { chmodSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { isDeepStrictEqual } from "node:util";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createBoard, type Host } from "../src/board.ts";
import type { MenuItem } from "../../../packages/contracts/generated/extension_board/MenuItem";
import { panelOf } from "../src/panel.ts";
import { readJira, spawnTwg, type Exec } from "../src/twg.ts";
import type { Element } from "../../../packages/contracts/generated/extension/Element";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";

type Raw = { key: string; summary: string; status: { name: string; category: string }; points?: number | null; assignee?: { id: string } | null; url?: string };

const raw = (key: string, status: string, category: string, over: Partial<Raw> = {}): Raw => ({ key, summary: `Do ${key}`, status: { name: status, category }, points: 2, assignee: null, url: `https://jira/${key}`, ...over });

type RawSprint = { name: string; end: string; capacity: number | null; tickets: Raw[] };

const SPRINT: RawSprint = { name: "Sprint 7", end: "2026-12-30", capacity: 10, tickets: [raw("A-1", "To Do", "new", { assignee: { id: "me" } }), raw("A-2", "Doing", "indeterminate", { assignee: { id: "me" } }), raw("A-3", "Code Review", "indeterminate"), raw("A-4", "Verify", "indeterminate"), raw("A-5", "Done", "done"), raw("A-6", "To Do", "new", { assignee: { id: "other" }, points: 3 })] };

const BACKLOG = { tickets: [raw("B-1", "To Do", "new"), raw("B-2", "To Do", "new", { assignee: { id: "me" }, points: null })] };

type Answers = Record<string, typeof SPRINT | typeof BACKLOG | { id: string }>;

const replies = (over: { sprint?: typeof SPRINT; backlog?: typeof BACKLOG } = {}) => ({
	"jira sprint active --json": over.sprint ?? SPRINT,
	"jira backlog --json": over.backlog ?? BACKLOG,
	"whoami --json": { id: "me" },
});

const fixture = (answers: Answers): Exec & { calls: string[] } => {
	const calls: string[] = [];

	const exec = async (args: readonly string[]) => {
		calls.push(args.join(" "));

		return { code: 0, stdout: JSON.stringify(answers[args.join(" ")]), stderr: "" };
	};

	return Object.assign(exec, { calls });
};

const panelFor = async (answers: Answers = replies(), filter: "mine" | "all" = "mine"): Promise<Panel> => {
	const exec = fixture(answers);
	const read = await readJira(exec);

	if (!read.ok) throw new Error("fixture read failed");

	return panelOf({ read: read.value, filter, linked: {}, ticked: new Set() });
};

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

const twgOnPath = (script: string): void => {
	const dir = mkdtempSync(join(tmpdir(), "jira-twg-"));

	writeFileSync(join(dir, "twg"), `#!/bin/sh\n${script}\n`);
	chmodSync(join(dir, "twg"), 0o755);
	vi.stubEnv("PATH", `${dir}:/usr/bin:/bin`);
};

afterEach(() => {
	vi.unstubAllEnvs();
	vi.useRealTimers();
});

describe("JR1", () => {
	it("jr1_every_jira_call_is_one_twg_run", async () => {
		twgOnPath(`echo "$@" >> "$TWG_LOG"; case "$*" in *sprint*) echo '${JSON.stringify(SPRINT)}';; *backlog*) echo '${JSON.stringify(BACKLOG)}';; *) echo '{"id":"me"}';; esac`);
		const log = join(mkdtempSync(join(tmpdir(), "jira-log-")), "calls");

		vi.stubEnv("TWG_LOG", log);

		const read = await readJira(spawnTwg);

		expect(read.ok).toBe(true);

		const calls = readFileSync(log, "utf8").trim().split("\n").toSorted();

		expect(calls).toEqual(["jira backlog --json", "jira sprint active --json", "whoami --json"]);
	});

	it("jr1_no_token_is_stored_or_logged", async () => {
		twgOnPath(`echo '${JSON.stringify(SPRINT)}'`);
		vi.stubEnv("ATLASSIAN_TOKEN", "s3cret-token");

		const out = vi.spyOn(console, "log");
		const err = vi.spyOn(console, "error");
		const stored: unknown[] = [];
		const board = createBoard({ exec: spawnTwg, show: async () => undefined, agents: async () => [], ...memory(undefined, stored) });

		await board.select(true);
		await board.select(false);

		expect(JSON.stringify([out.mock.calls, err.mock.calls, stored])).not.toContain("s3cret-token");
	});

	it("jr1_each_failure_is_named", async () => {
		twgOnPath("exit 0");
		vi.stubEnv("PATH", "/nonexistent");
		expect(await readJira(spawnTwg)).toEqual({ ok: false, failure: { kind: "missing" } });

		twgOnPath(`echo "Not signed in. Run twg login" >&2; exit 3`);
		expect(await readJira(spawnTwg)).toEqual({ ok: false, failure: { kind: "signed-out" } });

		twgOnPath(`printf '\\nboom: rate limited\\nsecond\\n' >&2; exit 2`);
		expect(await readJira(spawnTwg)).toEqual({ ok: false, failure: { kind: "failed", line: "boom: rate limited" } });

		twgOnPath(`echo 'not json'`);
		expect(await readJira(spawnTwg)).toEqual({ ok: false, failure: { kind: "failed", line: "twg jira sprint active did not print the JSON read" } });
	});
});

describe("JR2", () => {
	const lone = (panel: Panel): string => {
		expect(Object.values(panel.elements).map((element) => element.kind).toSorted()).toEqual(["stack", "text"]);

		return el(panel, "line", "text").text;
	};

	it("jr2_a_missing_or_signed_out_twg_shows_one_row", () => {
		expect(lone(panelOf({ failure: { kind: "missing" } }))).toContain("install");
		expect(lone(panelOf({ failure: { kind: "signed-out" } }))).toContain("twg login");
	});

	it("jr2_a_failed_call_shows_its_line", () => {
		expect(lone(panelOf({ failure: { kind: "failed", line: "boom" } }))).toContain("boom");
	});
});

describe("JR3", () => {
	it("jr3_tickets_sit_in_columns_by_status_category", async () => {
		const panel = await panelFor(replies(), "all");

		expect(el(panel, "board", "columns").columns.map((column) => column.title)).toEqual(["To do", "In progress", "In review"]);
		expect(columnOf(panel, "A-1")).toBe("To do");
		expect(columnOf(panel, "A-2")).toBe("In progress");
	});

	it("jr3_a_review_named_status_sits_in_review", async () => {
		const panel = await panelFor(replies(), "all");

		expect(columnOf(panel, "A-3")).toBe("In review");
		expect(columnOf(panel, "A-4")).toBe("In review");
	});

	it("jr3_done_is_a_count_not_cards", async () => {
		const panel = await panelFor(replies(), "all");

		expect(panel.elements["card-A-5"]).toBeUndefined();
		expect(textOf(panel)).toContain("1 done");
	});
});

describe("JR4", () => {
	it("jr4_the_header_shows_name_end_and_points", async () => {
		expect(el(await panelFor(), "head", "heading").text).toBe("Sprint 7 · ends 2026-12-30 · 13/10 pts");
	});

	it("jr4_no_capacity_shows_used_alone", async () => {
		expect(el(await panelFor(replies({ sprint: { ...SPRINT, capacity: null } })), "head", "heading").text).toBe("Sprint 7 · ends 2026-12-30 · 13 pts");
	});
});

describe("JR5", () => {
	it("jr5_a_card_has_title_then_six_slots_in_order", async () => {
		const exec = fixture(replies());
		const read = await readJira(exec);

		if (!read.ok) throw new Error("read");

		const panel = panelOf({ read: read.value, filter: "all", linked: { "A-2": { name: "Ada", state: "waiting" } }, ticked: new Set() });
		const card = el(panel, "card-A-2", "card");

		expect(card.title).toBe("Do A-2");
		expect(card.slots).toEqual([{ text: "Doing" }, { text: "A-2" }, { text: "Ada" }, { text: "2" }, { text: "me" }, { chip: "card-A-2-dot" }]);
		expect(el(panel, "card-A-2-dot", "chip").text).toBe("waiting");
		expect(el(panel, "card-A-3", "card").slots).toEqual([{ text: "Code Review" }, { text: "A-3" }, { text: "" }, { text: "2" }, { text: "" }, { text: "" }]);
	});

	it("jr5_a_change_repaints_one_slot", async () => {
		const before = await panelFor(replies(), "all");
		const moved = { ...SPRINT, tickets: SPRINT.tickets.map((ticket) => (ticket.key === "A-2" ? { ...ticket, points: 5 } : ticket)) };
		const after = await panelFor(replies({ sprint: moved }), "all");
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
		const panel = await panelFor(replies(), "all");

		expect(panel.elements["card-A-6"]).toBeDefined();
		expect(textOf(panel).some((text) => text.includes("hidden"))).toBe(false);
	});

	it("jr6_the_filter_survives_a_restart", async () => {
		const kept: Kept = { filter: null, links: {} };
		const shown: Panel[] = [];
		const host = (): Host => ({ exec: fixture(replies()), show: async (panel) => void shown.push(panel), agents: async () => [], ...memory(kept) });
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
		expect(el(panel, "row-B-2-meta", "text").text).toBe(" ·  · me");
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
		const board = createBoard({ exec: fixture(replies()), show: async (panel) => void shown.push(panel), agents: async () => agents, ...memory(store) });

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

		const exec = fixture(replies());
		const shown: Panel[] = [];
		const board = createBoard({ exec, show: async (panel) => void shown.push(panel), agents: async () => [], ...memory() });

		return { exec, shown, board };
	};

	it("jr9_selecting_the_mode_reads_once", async () => {
		const { exec, shown, board } = setup();

		await board.select(true);
		await board.select(true);

		expect(exec.calls).toHaveLength(3);
		expect(shown).toHaveLength(1);
	});

	it("jr9_a_timer_reads_while_selected", async () => {
		const { exec, shown, board } = setup();

		await board.select(true);
		await vi.advanceTimersByTimeAsync(60_000);

		expect(exec.calls).toHaveLength(6);
		expect(shown).toHaveLength(2);
		expect(shown[1]).toEqual(shown[0]);
	});

	it("jr9_nothing_is_read_while_unselected", async () => {
		const { exec, board } = setup();

		await vi.advanceTimersByTimeAsync(180_000);
		await board.select(true);
		await board.select(false);
		await vi.advanceTimersByTimeAsync(180_000);

		expect(exec.calls).toHaveLength(3);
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
		const sprints = [SPRINT, { ...SPRINT, name: "Sprint 8" }];
		const release: (() => void)[] = [];
		let held = true;
		let reads = 0;
		const shown: Panel[] = [];
		const answers: Answers = replies();

		const exec: Exec = async (args) => {
			const command = args.join(" ");
			const sprint = command === "jira sprint active --json" ? sprints[reads++] : undefined;

			if (held) await new Promise<void>((resolve) => release.push(resolve));

			return { code: 0, stdout: JSON.stringify(sprint ?? answers[command]), stderr: "" };
		};

		const board = createBoard({ exec, show: async (panel) => void shown.push(panel), agents: async () => [], ...memory() });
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

const writing = (fail: string | null = null): Exec & { calls: string[] } => {
	const base = fixture(replies());

	const exec = async (args: readonly string[]) => {
		const joined = args.join(" ");

		if (args[1] === "move" || args[2] === "add") {
			base.calls.push(joined);

			return joined.includes(fail ?? "\0") ? { code: 1, stdout: "", stderr: "boom: no such transition\n" } : { code: 0, stdout: "{}", stderr: "" };
		}

		return base(args);
	};

	return Object.assign(exec, { calls: base.calls });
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

const driven = (exec: Exec, over: Partial<Host> = {}) => {
	const shown: Panel[] = [];
	const spawned: { name: string; branch: string; prompt: string }[] = [];
	const sent: { agent: string; body: string }[] = [];
	const opened: string[] = [];
	const store: Kept = { filter: "all", links: {} };

	const board = createBoard({
		exec,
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
	it("jr10_the_status_button_lists_the_allowed_statuses", async () => {
		const items = menuOf(await panelFor(replies(), "all"), "card-A-2");
		const moves = flat(items).find((item) => item.kind === "submenu" && item.label === "Move to");

		expect(moves?.kind === "submenu" ? labels(moves.items) : []).toEqual(["To Do", "Code Review", "Verify", "Done"]);
	});

	it("jr10_choosing_a_status_moves_the_ticket", async () => {
		const exec = writing();
		const { board, shown } = driven(exec);

		await board.select(true);
		await board.move("A-1", "Doing");

		expect(exec.calls).toContain("jira move A-1 Doing --json");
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
	it("jr11_move_to_moves_the_ticket", async () => {
		const panel = await panelFor();
		const action = actionOf(menuOf(panel, "row-B-1"), "Doing");

		expect(action).toMatchObject({ name: "jira.move", args: { key: "B-1", status: "Doing" } });

		const exec = writing();
		const { board } = driven(exec);

		await board.select(true);
		await board.move("B-1", "Doing");

		expect(exec.calls).toContain("jira move B-1 Doing --json");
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

		expect(exec.calls.filter((call) => call.includes("sprint add"))).toEqual(["jira sprint add B-1 --json", "jira sprint add B-2 --json"]);
		expect(last(shown).elements["add-ticked"]).toBeUndefined();
	});

	it("jr12_the_menu_adds_one_row", async () => {
		expect(actionOf(menuOf(await panelFor(), "row-B-2"), "Add to sprint")).toMatchObject({ name: "jira.add", args: { keys: ["B-2"] } });
	});

	it("jr12_a_board_card_has_no_add_to_sprint", async () => {
		expect(labels(menuOf(await panelFor(), "card-A-1"))).not.toContain("Add to sprint");
	});
});

describe("JR13", () => {
	const panelWith = async (): Promise<Panel> => {
		const read = await readJira(fixture(replies()));

		if (!read.ok) throw new Error("read");

		return panelOf({ read: read.value, filter: "all", linked: {}, ticked: new Set(), agents: [{ id: "ag1", name: "Ada", state: "waiting", branch: "a-9-x" }] });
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

		expect(opened).toEqual(["https://jira/A-1"]);
		expect(exec.calls).toHaveLength(before);
	});
});

describe("JR14", () => {
	it("jr14_the_start_sheet_is_filled", async () => {
		const panel = await panelFor(replies({ sprint: { ...SPRINT, tickets: [raw("A-1", "To Do", "new", { summary: "Fix the login flow now please" })] } }), "all");
		const sheet = el(panel, "start-A-1", "sheet");
		const values = sheet.fields.map((id) => el(panel, id, "input").value);

		expect(values[0]).toBe("A-1 Fix the login flow");
		expect(values[1]).toBe("a-1-fix-the-login-flow-now-please");
		expect(values[2]).toContain("A-1");
		expect(values[2]).toContain("twg");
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
		const read = await readJira(fixture(replies()));

		if (!read.ok) throw new Error("read");

		const panel = panelOf({ read: read.value, filter: "all", linked: {}, ticked: new Set(), agents: [{ id: "ag1", name: "Ada", state: "waiting", branch: "a-9-x" }] });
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

		expect(exec.calls).toContain("jira move A-1 Doing --json");
		expect(exec.calls).toContain("jira move B-1 Doing --json");
	});

	it("jr15_sending_leaves_other_statuses", async () => {
		const exec = writing();
		const { board } = driven(exec);

		await board.select(true);
		await board.send("A-2", "ag1", {});
		await board.start("A-3", {});

		expect(exec.calls.filter((call) => call.startsWith("jira move"))).toEqual([]);
	});
});
