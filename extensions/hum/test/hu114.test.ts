import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import type { Element } from "../../../packages/contracts/generated/extension/Element";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { panelOf, type Row, type Wait } from "../src/panel.ts";
import { createRuns, type Host } from "../src/run.ts";
import { Kind } from "../src/schema.ts";
import { linesOf, rowsOf } from "./panel.ts";

const chart = { states: [{ id: "queued", label: "queued", visits: 1 }, { id: "building", label: "building", visits: 1, open: { agent: "agent-1" } }, { id: "checking", label: "checking", visits: 1, open: { agent: "agent-2" } }], arrows: [{ from: "queued", to: "building", taken: true }, { from: "building", to: "checking", taken: true }], current: "checking" };

const track = { chart, agent: "agent-2" };

const row = (todo: number, state: Row["state"], chip: string, over: Partial<Row> = {}): Row => ({ todo, title: `Todo ${todo}`, state, chip, kind: "docs", ...over });

const wait = (todo: number, over: Partial<Wait> = {}): Wait => ({ todo, title: `Todo ${todo}`, text: "Which way?", choices: ["left", "right"], steps: [], at: 0, step: "", cap: undefined, ...over });

const rootOf = (panel: Panel): string[] => {
	const root = panel.elements.root;

	return root?.kind === "stack" ? root.children : [];
};

const at = (panel: Panel, id: string): Element => {
	const element = panel.elements[id];

	if (element === undefined) throw new Error(`no ${id}`);

	return element;
};

const childrenOf = (panel: Panel, id: string): Element[] => {
	const element = at(panel, id);

	return "children" in element ? element.children.map((child) => at(panel, child)) : [];
};

const mixed = () =>
	panelOf([wait(3)], [row(1, "landed", "landed"), row(2, "stuck", "stuck: x"), row(3, "running", "checking", track), row(4, "running", "building"), row(5, "queued", "queued"), row(6, "waiting", "waits on #3"), row(7, "queued", "queued")]);

describe("HU114", () => {
	it("hu114_the_panel_holds_two_lines_then_one_list_and_no_row_or_head", () => {
		const panel = mixed();
		const kinds = rootOf(panel).map((id) => at(panel, id).kind);

		expect(kinds).toEqual(["heading", "sentence", ...Array(7).fill("wait-row")]);
		expect(Object.values(panel.elements).some((element) => element.kind === "row")).toBe(false);
		expect(linesOf(panel).some((line) => /NEEDS YOU|of \d+ landed/.test(line))).toBe(false);
	});

	it("hu114_line_one_names_who_needs_the_user", () => {
		expect(linesOf(panelOf([], [row(303, "stuck", "stuck: x")]))[0]).toBe("#303 needs you.");
		expect(linesOf(panelOf([wait(270)], [row(303, "stuck", "stuck: x"), row(270, "queued", "queued")]))[0]).toBe("#303 and #270 need you.");
		expect(linesOf(panelOf([wait(306)], [row(303, "stuck", "stuck: x"), row(270, "stuck", "stuck: y"), row(306, "queued", "queued")]))[0]).toBe("#270, #303 and #306 need you.");
		expect(at(panelOf([], [row(1, "stuck", "stuck: x")]), "lead")).toMatchObject({ tone: "amber" });
	});

	it("hu114_line_one_with_nobody_says_nothing_needs_you", () => {
		const panel = panelOf([], [row(1, "running", "building")]);

		expect(at(panel, "lead")).toEqual({ kind: "heading", text: "Nothing needs you.", tone: "text" });
	});

	it("hu114_line_two_orders_its_parts_and_leaves_out_empty_ones", () => {
		const panel = panelOf([], [row(304, "running", "checking"), row(309, "running", "building"), row(305, "queued", "queued"), row(310, "queued", "queued"), row(306, "waiting", "waits on #303"), row(307, "waiting", "waits on #304"), row(1, "landed", "landed"), row(2, "landed", "landed")]);

		expect(linesOf(panel)[1]).toBe("Running #304 at checking, #309 at building · Queued #305, #310 · Waiting #306 (waits on #303), #307 (waits on #304) · 2 landed.");
		expect(linesOf(panelOf([], [row(5, "queued", "queued")]))[1]).toBe("Queued #5.");
	});

	it("hu114_each_number_outside_brackets_is_a_link_to_its_row", () => {
		const panel = panelOf([], [row(306, "waiting", "waits on #303"), row(303, "running", "building")]);
		const line = at(panel, "line");
		const parts = line.kind === "sentence" ? line.parts : [];

		expect(parts.filter((part) => part.link !== undefined).map((part) => [part.text, part.link])).toEqual([["#303", "wait-303"], ["#306", "wait-306"]]);
	});

	it("hu114_a_todo_in_line_one_is_not_named_again", () => {
		const panel = panelOf([wait(3)], [row(2, "stuck", "stuck: x"), row(3, "running", "checking"), row(4, "running", "building")]);

		expect(linesOf(panel)).toEqual(["#2 and #3 need you.", "Running #4 at building."]);
	});

	it("hu114_landed_is_a_count_of_pushed_landings_only", () => {
		const panel = panelOf([wait(1)], [row(1, "stuck", "landed locally, not pushed"), row(2, "landed", "landed")]);

		expect(linesOf(panel)[1]).toBe("1 landed.");
	});

	it("hu114_line_two_is_absent_when_every_part_is_empty", () => {
		const panel = panelOf([], [row(1, "stuck", "stuck: x")]);

		expect(linesOf(panel)).toEqual(["#1 needs you."]);
		expect(rootOf(panel)).toEqual(["lead", "wait-1"]);
	});

	it("hu114_rows_run_stuck_asks_running_queued_waiting_landed", () => {
		expect(rootOf(mixed()).slice(2)).toEqual(["wait-2", "wait-3", "wait-4", "wait-5", "wait-7", "wait-6", "wait-1"]);
	});

	it("hu114_an_open_question_is_merged_into_its_todos_row", () => {
		const panel = mixed();

		expect(rowsOf(panel).filter((each) => each.title === "#3 Todo 3")).toHaveLength(1);
		expect(childrenOf(panel, "wait-3").map((child) => child.kind)).toEqual(["heading", "decision-head", "fact-row", "fact-row", "action-bar", "statechart"]);
	});

	it("hu114_each_row_has_its_icon_tone_and_chip", () => {
		const panel = mixed();

		const looks = (id: string) => {
			const element = at(panel, id);
			const chip = element.kind === "wait-row" && element.chip != null ? at(panel, element.chip) : undefined;

			return element.kind === "wait-row" ? [element.icon, element.tone, chip?.kind === "chip" ? chip.text : undefined] : [];
		};

		expect(looks("wait-2")).toEqual(["circle-x", "fault", "stuck"]);
		expect(looks("wait-3")).toEqual(["message-circle-question", "waiting", "asks"]);
		expect(looks("wait-4")).toEqual(["loader-circle", "neutral", "building"]);
		expect(looks("wait-5")).toEqual(["clock", "quiet", "queued"]);
		expect(looks("wait-6")).toEqual(["hourglass", "quiet", "waits on #3"]);
		expect(looks("wait-1")).toEqual(["circle-check", "pass", "landed"]);
	});

	it("hu114_a_landed_todo_with_unlanded_files_has_the_unlanded_files_chip", () => {
		const panel = panelOf([], [row(1, "landed", "worktree holds unlanded changes: a.md, b.md", { unlanded: ["a.md", "b.md"] })]);

		expect(at(panel, "wait-1-chip")).toEqual({ kind: "chip", text: "unlanded files", tone: "waiting" });
		expect(at(panel, "wait-1-state")).toMatchObject({ value: "worktree holds unlanded changes: a.md, b.md" });
	});

	it("hu114_the_choice_follows_its_todo_when_rows_reorder", () => {
		const before = panelOf([], [row(1, "queued", "queued"), row(2, "queued", "queued")]);
		const after = panelOf([], [row(1, "running", "building"), row(2, "queued", "queued")]);

		expect(rootOf(before).slice(-2)).toEqual(["wait-1", "wait-2"]);
		expect(rootOf(after).slice(-2)).toEqual(["wait-1", "wait-2"]);
		expect(at(after, "wait-2")).toMatchObject({ title: "#2 Todo 2" });
	});

	it("hu114_the_detail_holds_title_question_facts_actions_then_the_track", () => {
		const panel = panelOf([wait(3)], [row(3, "running", "checking", track)]);

		expect(at(panel, "wait-3")).toMatchObject({ title: "#3 Todo 3" });
		expect(childrenOf(panel, "wait-3").map((child) => child.kind)).toEqual(["heading", "decision-head", "fact-row", "fact-row", "action-bar", "statechart"]);
		expect(at(panel, "wait-3-kind")).toMatchObject({ label: "Kind", value: "docs", icon: "list-checks" });
	});

	it("hu114_the_state_fact_holds_the_full_state_text", () => {
		const panel = panelOf([], [row(2, "stuck", "stuck: check failed after 3 tries")]);

		expect(at(panel, "wait-2-state")).toMatchObject({ label: "State", value: "stuck: check failed after 3 tries", icon: "circle-x" });
	});

	it("hu114_an_open_question_keeps_its_choices_then_write_a_note", () => {
		const panel = panelOf([wait(3)], [row(3, "queued", "queued")]);
		const bar = at(panel, "wait-3-actions");

		// SAFETY: every child of this action bar is a button, which carries a label.
		expect(bar.kind === "action-bar" ? [bar.default, ...bar.children.map((id) => (at(panel, id) as { label: string }).label)] : []).toEqual(["wait-3-choice-0", "left", "right", "Write a note"]);
	});

	it("hu114_a_todo_with_an_agent_has_open_agent_as_default", () => {
		const panel = panelOf([], [row(3, "running", "checking", track)]);
		const bar = at(panel, "wait-3-actions");
		const open = at(panel, "wait-3-open");

		expect(bar).toMatchObject({ default: "wait-3-open", children: ["wait-3-open", "wait-3-note"] });
		expect(open).toMatchObject({ label: "Open Agent", action: { name: "open", open: { agent: "agent-2" } } });
	});

	it("hu114_a_todo_with_no_agent_has_no_open_agent", () => {
		const panel = panelOf([], [row(3, "running", "building")]);

		expect(Object.keys(panel.elements).some((id) => id.endsWith("-open"))).toBe(false);
	});

	it("hu114_queued_and_waiting_have_write_a_note_only", () => {
		const panel = panelOf([], [row(5, "queued", "queued", track), row(6, "waiting", "waits on #5", track)]);

		expect(at(panel, "wait-5-actions")).toMatchObject({ children: ["wait-5-note"] });
		expect(at(panel, "wait-6-actions")).toMatchObject({ children: ["wait-6-note"] });
	});

	it("hu114_a_handed_back_todo_is_not_listed", async () => {
		const panels: Panel[] = [];
		const fix = Kind.parse(JSON.parse(readFileSync(new URL("../defaults/kinds/fix.json", import.meta.url), "utf8")));

		const kind = Kind.parse({
			...fix,
			machine: { id: "short", version: "1", initial: "working", states: { working: { invoke: { src: "work", onDone: { target: "done" }, onError: { target: "stuck" } } }, stuck: { tags: ["stuck"] }, done: { type: "final" } } },
		});

		const host: Host = {
			todo: async (id) => ({ id, title: `Todo ${id}`, body: "Kind: fix", refs: [] }),
			pad: async () => "",
			comments: async () => [],
			settings: async () => ({ todosAtOnce: 5, runCap: 8 }),
			spawn: async () => ({ id: "agent-1" }),
			ask: async () => undefined,
			send: async () => undefined,
			show: async (panel) => void panels.push(panel),
			has: async () => false,
			complete: async () => undefined,
			handToUser: async () => undefined,
			openPr: async () => ({ number: 0 }),
			armAutoMerge: async () => undefined,
		};

		const runs = createRuns(host, { kinds: { fix: kind }, roles: {} });

		await runs.owned(7);
		await runs.owned(8);
		await runs.ended("agent-1", "error");

		expect(rowsOf(panels.at(-1)).map((row) => row.title)).toContain("#7 Todo 7");

		await runs.answered(7, { choice: "Stop" });

		const last = panels.at(-1);

		expect(rowsOf(last).map((row) => row.title)).not.toContain("#7 Todo 7");
		expect(linesOf(last).join(" ")).not.toContain("#7");
	});
});
