import { describe, expect, it } from "vitest";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import type { Tally } from "../src/saved.ts";
import { NONE, oddsOf, type Standing } from "../src/rows.ts";
import { buttonsOf } from "./panel.ts";
import { frame, setup } from "./pr.ts";

const facts = (panel: Panel | undefined, id = 1): Record<string, string> => {
	const element = panel?.elements[`wait-${id}-facts`];

	return element?.kind === "facts" ? Object.fromEntries(element.rows.map((row) => [row.label, row.value])) : {};
};

const odds = (over: Partial<Standing>) => oddsOf({ ...NONE, ...over });

const landing = async (tally?: Tally, body?: string) => {
	const t = setup({ tally, body });

	await t.runs.owned(1);

	return { t, odds: facts(t.panel()).Odds };
};

describe("HU158", () => {
	it("hu158_the_detail_part_order", async () => {
		const t = setup();

		await t.runs.owned(1);

		const row = t.panel()?.elements["wait-1"];
		const parts = row?.kind === "wait-row" ? row.children.map((id) => id.replace("wait-1-", "")) : [];

		expect(parts).toEqual(["kind", "title", "now", "actions", "details", "path"]);
	});

	it("hu158_holds_it_and_no_you_fact", async () => {
		const t = setup();

		await t.runs.owned(1);

		const held = t.panel()?.elements["wait-1-facts"];

		expect(held?.kind === "facts" ? held.rows[0] : undefined).toMatchObject({ label: "Holds it", value: "#1 Review" });
		expect(facts(t.panel()).You).toBeUndefined();
	});

	it("hu158_odds_verdicts", () => {
		expect(odds({ done: true })).toBeUndefined();
		expect(odds({ dropped: true })).toBeUndefined();
		expect(odds({ dropped: true, pr: true })?.verdict).toBe("PR open");
		expect(odds({ stuck: true })).toMatchObject({ verdict: "Blocked", note: "no Agent is on it" });
		expect(odds({ silent: true })).toMatchObject({ verdict: "Blocked", note: "its Agent is silent" });
		expect(odds({ blocker: "Fix the login" })).toMatchObject({ verdict: "Waiting", note: "after Fix the login" });
		expect(odds({})?.verdict).toBe("No history");
	});

	it("hu158_odds_no_ended_todo_of_the_kind", async () => {
		expect((await landing()).odds).toBe("No history");
	});

	it("hu158_odds_no_review_step_no_pr", async () => {
		const t = setup({ kind: "plain", requiresPr: false });

		await t.runs.owned(1);

		expect(facts(t.panel()).Odds).toBe("Blocked");
	});

	it("hu158_odds_no_review_step_with_a_pr", async () => {
		const t = setup({ kind: "plain", requiresPr: true });

		await t.runs.owned(1);

		expect(facts(t.panel()).Odds).toBe("Uncertain");
	});

	it("hu158_odds_the_count_prefix", async () => {
		const said = async (ended: number, landed: number) => (await landing({ loop: { ended, landed } })).odds;

		expect(await said(10, 8)).toBe("Likely  ▮▮▮▮▮▮▮▮▯▯  8/10 loop");
		expect(await said(9, 9)).toBe("Likely  ▮▮▮▮▮▮▮▮▮▮  9/9 loop");
		expect(await said(1, 1)).toBe("Uncertain  ▮▮▮▮▮▮▮▮▮▮  1/1 loop");
		expect(await said(10, 7)).toBe("Uncertain  ▮▮▮▮▮▮▮▯▯▯  7/10 loop");
	});

	it("hu158_a_dropped_row_has_no_odds_without_a_pr", async () => {
		const t = setup();

		await t.runs.owned(1);
		await t.runs.halted(1);

		expect(facts(t.panel()).Odds).toBeUndefined();
	});

	it("hu158_a_dropped_row_with_an_open_pr_says_so", async () => {
		const t = setup();

		await t.follow();
		await t.runs.halted(1);

		expect(facts(t.panel()).Odds).toBe("PR open");
	});

	it("hu158_finished_is_not_counted", async () => {
		const t = setup({ kind: "chore" });

		await t.runs.owned(1);
		await t.runs.reported({ agent: "agent-1", event: "done" });

		expect(t.kept.tally).toEqual({});
		expect(facts(t.panel()).Odds).toBeUndefined();
	});

	it("hu158_a_split_todo_counts_by_its_own_end", async () => {
		const t = setup({ tally: { loop: { ended: 3, landed: 2 } } });

		await t.follow();
		await t.runs.pr(1, frame({ state: "merged", approved: true }));

		expect(t.kept.tally).toMatchObject({ loop: { ended: 4, landed: 3 } });
	});

	it("hu158_no_time_and_no_late", async () => {
		const t = setup({ tally: { loop: { ended: 10, landed: 9 } } });

		await t.runs.owned(1);

		const all = JSON.stringify(t.panel());

		expect(all).not.toMatch(/usual|\blate\b|overdue/i);
	});

	it("hu158_a_todo_is_counted_once_when_it_ends", async () => {
		const t = setup();

		await t.follow();
		await t.runs.pr(1, frame({ state: "merged", approved: true }));
		await t.runs.pr(1, frame({ state: "merged", approved: true }));

		expect(t.kept.tally).toMatchObject({ loop: { ended: 1, landed: 1 } });
	});

	it("hu158_giving_back_removes_the_count", async () => {
		const t = setup();

		await t.runs.owned(1);
		await t.runs.halted(1);

		expect(t.kept.tally).toEqual({ loop: { ended: 1, landed: 0 } });

		await t.runs.returned(1);

		expect(t.kept.tally).toEqual({ loop: { ended: 0, landed: 0 } });
	});

	it("hu158_the_icons_and_files_stay", async () => {
		const t = setup();

		await t.follow();

		expect(buttonsOf(t.panel(), "wait-1").map((button) => button.label)).toContain("Stop");
	});
});
