import { describe, expect, it } from "vitest";
import { panelOf, type Row } from "../src/panel.ts";
import { fixture } from "./panel.ts";

const LONG = "x".repeat(300);

const landedRow = (todo: number, over: Partial<Row> = {}): Row => fixture(todo, { place: "landed", turn: undefined, rung: 6, endedAt: 1_000 + todo, ...over });

describe("HU228", () => {
	it("hu228_a_220_character_title_is_cut_and_rupd_accepts_it", () => {
		const panel = panelOf([fixture(1, { title: LONG, note: LONG, after: LONG, place: "queued", turn: undefined, chip: "next" })]);
		const long = Object.values(panel.elements).flatMap((element) => (element.kind === "text" ? [element.text] : element.kind === "wait-row" || element.kind === "heading" ? [element.kind === "wait-row" ? element.title : element.text] : []));

		expect(long.every((text) => text.length <= 200)).toBe(true);
		expect(long.some((text) => text.endsWith("…"))).toBe(true);
	});

	it("hu228_details_shows_the_full_title", () => {
		const panel = panelOf([fixture(1, { title: LONG, place: "queued", turn: undefined, chip: "next" })]);

		const full = Object.entries(panel.elements).filter(([id]) => id.startsWith("wait-1-full-")).map(([, element]) => (element.kind === "text" ? element.text : "")).join("");

		expect(full).toBe(LONG);
	});

	it("hu228_forty_rows_stay_under_the_element_cap", () => {
		const rows = Array.from({ length: 45 }, (_, index) => landedRow(index + 1, { branch: `build/b${index}`, odds: { verdict: "Likely", tone: "green", ratio: "9/10 ui" } }));
		const first = panelOf(rows, 2_000);

		expect(Object.keys(first.elements).length).toBeLessThan(500);
		expect(first.elements["fold-landed since yesterday-older"]).toMatchObject({ kind: "button", label: "Show older" });
	});

	it("hu228_show_older_reveals_the_rest", () => {
		const rows = Array.from({ length: 45 }, (_, index) => landedRow(index + 1));
		const first = panelOf(rows, 2_000);

		const older = panelOf(rows, 2_000, { "landed since yesterday": 1 });

		expect(older.elements["fold-landed since yesterday-newest"]).toMatchObject({ kind: "button", label: "Show newest" });
		expect(Object.keys(first.elements).filter((id) => /^wait-\d+$/.test(id))).not.toEqual(Object.keys(older.elements).filter((id) => /^wait-\d+$/.test(id)));
	});

	it("hu228_sixty_rows_of_every_kind_stay_under_the_element_cap", () => {
		const heavy = { branch: "build/b", odds: { verdict: "Likely", tone: "green", ratio: "9/10 ui", bar: { done: 9, total: 10 }, note: "after review" }, facts: [{ label: "Holds it", value: "x" }, { label: "Cost", value: "y" }] } as const;
		const kinds: Partial<Row>[] = [{ turn: "you" }, { turn: "stuck" }, { place: "queued", turn: undefined, chip: "next" }, { place: "landed", turn: undefined, rung: 6, endedAt: 1_500 }];

		for (const kind of kinds) {
			const rows = Array.from({ length: 60 }, (_, index) => fixture(index + 1, { ...heavy, ...kind }));

			expect(Object.keys(panelOf(rows, 2_000).elements).length).toBeLessThan(500);
		}
	});
});
