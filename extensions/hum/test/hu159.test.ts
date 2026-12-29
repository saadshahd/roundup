import { describe, expect, it } from "vitest";
import { panelOf } from "../src/panel.ts";
import type { Row } from "../src/panel.ts";
import { fixture, waitFixture } from "./panel.ts";

const NOON = new Date(2026, 11, 28, 12).getTime();

const DAY = 86_400_000;

const tree = (panel: ReturnType<typeof panelOf>) => {
	const root = panel.elements.root;

	return root?.kind === "stack" ? root.children : [];
};

describe("HU159", () => {
	it("hu159_the_list_order_and_folds", () => {
		const panel = panelOf([
			fixture(1, { place: "queued", turn: undefined, chip: "next" }),
			fixture(2, { turn: "agent", step: "Build" }),
			fixture(3, { turn: "stuck", cause: "no step started", wait: waitFixture(3, { choices: ["Run again", "Stop"] }) }),
			fixture(4, { place: "waiting", turn: undefined, chip: "waits on #1" }),
			fixture(5, { place: "landed", turn: undefined, endedAt: NOON }),
			fixture(6, { place: "landed", turn: undefined, unreviewed: true }),
			fixture(7, { place: "stopped", turn: undefined }),
			fixture(8, { place: "landed", turn: undefined, finished: true, endedAt: NOON }),
		], NOON);

		expect(tree(panel)).toEqual(["head", "add", "add-go", "wait-3", "fold-moving", "fold-queued", "fold-landed since yesterday", "fold-merged, not reviewed", "fold-dropped", "fold-finished"]);
		expect(panel.elements.head).toEqual({ kind: "heading", text: "1 needs you" });
		expect(panel.elements["fold-queued"]).toMatchObject({ kind: "fold", heading: "queued", count: 2, children: ["wait-1", "wait-4"] });
	});

	it("hu159_a_row_and_closed_folds", () => {
		const panel = panelOf([fixture(2, { turn: "agent", step: "Build", now: "Build Agent is working on it.", since: NOON })], NOON);

		expect(panel.elements["wait-2"]).toMatchObject({ kind: "wait-row", mark: "now", holder: "Build Agent", age: NOON, sentence: "Build Agent is working on it." });
		expect(panelOf([fixture(2, { turn: "agent" })], NOON).elements.head).toEqual({ kind: "heading", text: "Nothing needs you" });
	});

	it("hu159_empty_and_unpicked_copy", () => {
		const panel = panelOf([], NOON);

		expect(panel.elements.head).toEqual({ kind: "heading", text: "Nothing needs you" });
		expect(panel.elements.empty).toEqual({ kind: "heading", text: "Give Hum something to do" });
		expect(panel.elements["empty-line"]).toEqual({ kind: "text", text: "Hum picks the type of work and shows its path here." });
	});

	it("hu159_how_long_a_todo_stays_listed", () => {
		const landed = (todo: number, over: Partial<Row>) => fixture(todo, { place: "landed", turn: undefined, ...over });
		const panel = panelOf([landed(1, { endedAt: NOON - DAY }), landed(2, { endedAt: NOON - 3 * DAY }), landed(3, { unreviewed: true, endedAt: NOON - 9 * DAY })], NOON);

		expect(Object.keys(panel.elements).filter((id) => /^wait-\d$/.test(id))).toEqual(["wait-1", "wait-3"]);
		const dropped = fixture(4, { place: "stopped", turn: undefined, endedAt: NOON - 3 * DAY });

		expect(panelOf([dropped], NOON).elements["wait-4"]).toBeUndefined();
		expect(panelOf([landed(1, { endedAt: NOON - DAY })], NOON + DAY).elements["wait-1"]).toBeUndefined();
	});

	it("hu159_since_yesterday_uses_the_clock_without_a_timer", () => {
		const rows = [fixture(1, { place: "landed", turn: undefined, endedAt: NOON })];

		expect(panelOf(rows, NOON + DAY).elements["wait-1"]).toBeDefined();
		expect(panelOf(rows, NOON + 2 * DAY).elements["wait-1"]).toBeUndefined();
	});
});
