import { describe, expect, it } from "vitest";
import { panelOf } from "../src/panel.ts";
import { fixture } from "./panel.ts";

const row = fixture(3, { odds: { verdict: "Likely", tone: "green", bar: { done: 9, total: 10 }, ratio: "9/10 ui", note: "after review" }, branch: "build/reports-bulk-drop", facts: [{ label: "Holds it", value: "#3 Build" }] });

describe("HU229", () => {
	it("hu229_odds_is_a_pill_bar_ratio_and_note", () => {
		const panel = panelOf([row]);
		const details = panel.elements["wait-3-details"];

		expect(details).toMatchObject({ kind: "details" });
		expect(panel.elements["wait-3-facts"]).toMatchObject({ kind: "facts", rows: [{ label: "Holds it" }, { label: "Odds", value: "Likely  9/10 ui" }] });
		expect(panel.elements["wait-3-odds-bar"]).toEqual({ kind: "progress", done: 9, total: 10, label: "9 of 10 landed" });
		expect(panel.elements["wait-3-odds-note"]).toMatchObject({ text: "after review", quiet: true });
	});

	it("hu229_branch_is_a_copyable_chip", () => {
		expect(panelOf([row]).elements["wait-3-branch"]).toEqual({ kind: "value-chip", text: "build/reports-bulk-drop", tone: "text", copy: true });
	});

	it("hu229_the_closed_trigger_previews_odds_and_branch", () => {
		expect(panelOf([row]).elements["wait-3-details"]).toMatchObject({ summary: "Details · 9/10 ui · build/reports-bulk-drop" });
	});

	it("hu229_details_has_no_you_row", () => {
		expect(JSON.stringify(panelOf([row]))).not.toMatch(/"You"|Will it land/);
	});

	it("hu229_details_shows_no_cost_and_no_alert", () => {
		expect(JSON.stringify(panelOf([row]))).not.toMatch(/\$|token|price|alert|toast|badge/i);
	});

	it("hu229_each_land_row_maps_to_a_pill", () => {
		const verdicts = [{ verdict: "Likely", tone: "green" }, { verdict: "Blocked", tone: "red" }, { verdict: "Waiting", tone: "text" }] as const;

		for (const odds of verdicts) expect(JSON.stringify(panelOf([fixture(3, { odds })]))).toContain(odds.verdict);
	});

	it("hu229_odds_is_absent_once_ended", () => {
		const panel = panelOf([fixture(4, { place: "landed", turn: undefined, rung: 6, branch: "build/x" })]);

		expect(JSON.stringify(panel)).not.toContain("Odds");
	});
});
