import { describe, expect, it } from "vitest";
import { createEnded } from "../src/ended.ts";
import { panelOf, type Row } from "../src/panel.ts";
import { fixture } from "./panel.ts";

const landed = (todo: number): Row => fixture(todo, { place: "landed", turn: undefined, rung: 6, endedAt: 1_000 + todo });

const needing = (todo: number): Row => fixture(todo, { turn: "you" });

const FOLD = "landed since yesterday";

const waits = (panel: ReturnType<typeof panelOf>) => Object.keys(panel.elements).filter((id) => /^wait-\d+$/.test(id));

describe("HU230", () => {
	const rows = [...Array.from({ length: 13 }, (_, i) => needing(i + 1)), ...Array.from({ length: 7 }, (_, i) => landed(i + 100))];

	it("hu230_paging_one_group_leaves_the_others_on_their_first_page", () => {
		const first = panelOf(rows, 2_000);
		const moved = panelOf(rows, 2_000, { needs: 2 });

		expect(moved.elements["needs-newest"]).toBeDefined();
		expect(moved.elements["needs-older"]).toBeUndefined();
		expect(moved.elements[`fold-${FOLD}-older`]).toBeDefined();
		expect(moved.elements[`fold-${FOLD}-newest`]).toBeUndefined();
		expect(waits(moved).filter((id) => Number(id.slice(5)) >= 100)).toEqual(waits(first).filter((id) => Number(id.slice(5)) >= 100));
	});

	it("hu230_each_fold_pages_on_its_own", () => {
		const moved = panelOf(rows, 2_000, { [FOLD]: 1 });

		expect(moved.elements[`fold-${FOLD}-newest`]).toMatchObject({ action: { name: "hum.newest", args: { group: FOLD } } });
		expect(moved.elements["needs-newest"]).toBeUndefined();
	});

	it("hu230_a_group_never_shows_an_empty_page", () => {
		const past = panelOf(rows, 2_000, { [FOLD]: 9 });

		expect(waits(past).some((id) => Number(id.slice(5)) >= 100)).toBe(true);
	});

	it("hu230_older_and_newest_name_their_group", () => {
		const panel = panelOf(rows, 2_000, { needs: 1 });

		expect(panel.elements["needs-older"]).toMatchObject({ action: { name: "hum.older", args: { group: "needs" } } });
		expect(panel.elements["needs-newest"]).toMatchObject({ action: { name: "hum.newest", args: { group: "needs" } } });
	});

	it("hu230_older_twice_reaches_the_third_page_and_newest_returns", async () => {
		const paging = new Map<string, number>();
		let shown = panelOf(rows, 2_000);
		const first = shown;
		const ended = createEnded({}, { landed: new Set(), unreviewed: new Set(), through: new Map(), stopped: new Set(), stoppedAt: new Map(), deleting: new Set(), paging, redraw: async () => { shown = panelOf(rows, 2_000, Object.fromEntries(paging)); } });

		await ended.older("needs");
		await ended.older("needs");
		expect(shown.elements["needs-older"]).toBeUndefined();
		expect(shown.elements["needs-newest"]).toBeDefined();
		expect(waits(shown)).not.toEqual(waits(first));

		await ended.newest("needs");
		expect(shown.elements["needs-older"]).toBeDefined();
		expect(shown.elements["needs-newest"]).toBeUndefined();
	});
});
