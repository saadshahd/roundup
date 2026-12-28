import { afterEach, describe, expect, it, vi } from "vitest";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { Type } from "../src/type.ts";
import type { Audit } from "../src/audit/types.ts";
import type { Tally } from "../src/saved.ts";
import { addTimes, isLate, joinPast, medianOf, usualStep, usualTotal } from "../src/usual.ts";
import { frame, setup } from "./pr.ts";

const MIN = 60_000;

const spread = (count: number, each: number): number[] => Array.from({ length: count }, (_, at) => each + at * MIN);

const entry = (steps: number, total?: number): Tally[string] => ({ ended: 18, landed: 14, steps: { Review: spread(steps, 5 * MIN) }, total: total === undefined ? undefined : spread(total, 40 * MIN) });

const facts = (panel: Panel | undefined): Record<string, string> => {
	const element = panel?.elements["wait-1-facts"];

	return element?.kind === "facts" ? Object.fromEntries(element.rows.map((row) => [row.label, row.value])) : {};
};

const found = (over: Partial<Audit["types"][number]> = {}): Audit => ({
	types: [{ type: Type.parse({ name: "loop", end: "merged", steps: [{ id: "merge", name: "Review", does: "Reviews", who: "Agent", prompt: "Review." }] }), asks: 20, withPr: 4, merged: 4, landed: 3, times: { merge: [MIN, 2 * MIN] }, issues: 0, examples: [], ...over }],
	placed: 20, fitNone: 0, tooLittle: false, github: true, unreadable: [], held: { tried: 0, fit: 0 },
});

afterEach(() => void vi.useRealTimers());

describe("HU214", () => {
	it("hu214_a_step_time_runs_from_the_one_before", async () => {
		vi.useFakeTimers({ toFake: ["Date"] });

		const t = setup();

		await t.runs.owned(1);
		vi.setSystemTime(Date.now() + 12 * MIN);
		await t.runs.reported({ agent: "agent-1", event: "approve" });
		vi.setSystemTime(Date.now() + 3 * MIN);
		await t.runs.pr(1, frame({ state: "merged", approved: true }));

		expect(t.kept.tally.loop?.steps?.Review).toEqual([12 * MIN]);
		expect(t.kept.tally.loop?.total).toEqual([15 * MIN]);
	});

	it("hu214_audit_and_own_runs_are_counted_together", () => {
		const joined = joinPast({ loop: { ended: 10, landed: 9, steps: { Review: [3 * MIN] } } }, found());

		expect(joined.loop).toMatchObject({ ended: 14, landed: 12, steps: { Review: [3 * MIN, MIN, 2 * MIN] } });
	});

	it("hu214_will_it_land_counts_both", async () => {
		const t = setup({ tally: joinPast({ loop: { ended: 10, landed: 10 } }, found({ withPr: 8, landed: 4 })) });

		await t.runs.owned(1);

		expect(facts(t.panel())["Will it land?"]).toBe("Likely. 14 of 18 loop Todos have landed.");
	});

	it("hu214_a_changed_type_keeps_its_counts", () => {
		const own: Tally = { loop: { ended: 3, landed: 3 } };

		expect(joinPast(own, found({ withPr: 0, landed: 0 })).loop).toMatchObject({ ended: 3, landed: 3 });
	});

	it("hu214_no_github_starts_with_own_counts", () => {
		const own: Tally = { loop: { ended: 3, landed: 2 } };

		expect(joinPast(own, found({ withPr: undefined, merged: undefined, landed: undefined })).loop).toMatchObject({ ended: 3, landed: 2 });
		expect(joinPast(own, undefined)).toBe(own);
	});

	it("hu214_usual_needs_5_cases", async () => {
		expect(usualTotal(entry(0, 4))).toBeUndefined();
		expect(usualTotal(entry(0, 5))).toBe("42 min is usual");
		expect(usualStep(entry(1), "Review")).toBeUndefined();
		expect(usualStep(entry(5), "Review")).toBe("7 min");
		expect(medianOf([5, 1, 3])).toBe(3);

		const t = setup({ tally: { loop: entry(0, 5) } });

		await t.runs.owned(1);

		const path = t.panel()?.elements["wait-1-path"];

		expect(path?.kind === "path" ? path.steps[0]?.note : undefined).toBe("42 min is usual");
	});

	it("hu214_late_needs_10_cases", () => {
		expect(isLate(entry(9), "Review", 99 * MIN)).toBe(false);
		expect(isLate(entry(10), "Review", 99 * MIN)).toBe(true);
		expect(isLate(entry(10), "Review", 9 * MIN)).toBe(false);
		expect(isLate(entry(0), "Review", 99 * MIN)).toBe(false);
	});

	it("hu214_late_shows_on_the_line_the_fold_and_will_it_land", async () => {
		vi.useFakeTimers({ toFake: ["Date"] });

		const t = setup({ tally: { loop: entry(10) } });

		await t.runs.owned(1);
		vi.setSystemTime(Date.now() + 99 * MIN);
		await t.runs.late();

		const panel = t.panel();
		const row = panel?.elements["wait-1"];
		const fold = panel?.elements["fold-moving"];

		expect(row?.kind === "wait-row" ? row.holder : undefined).toBe("Review Agent · late");
		expect(fold?.kind === "fold" ? `${fold.count} ${fold.heading}` : undefined).toBe("1 moving, 1 late");
		expect(facts(panel)["Holds it"]).toBe("#1 Review · late");
		expect(facts(panel)["Will it land?"]).toMatch(/ That step usually takes 10 min\.$/);
	});

	it("hu214_the_tick_draws_only_when_a_todo_becomes_late", async () => {
		vi.useFakeTimers({ toFake: ["Date"] });

		const t = setup({ tally: { loop: entry(10) } });

		await t.runs.owned(1);

		const drawn = t.panels.length;

		await t.runs.late();
		expect(t.panels.length).toBe(drawn);

		vi.setSystemTime(Date.now() + 99 * MIN);
		await t.runs.late();
		expect(t.panels.length).toBe(drawn + 1);

		await t.runs.late();
		expect(t.panels.length).toBe(drawn + 1);
	});

	it("hu214_the_users_time_is_not_late", async () => {
		vi.useFakeTimers({ toFake: ["Date"] });

		const t = setup({ tally: { loop: entry(10) } });

		await t.runs.owned(1);
		await t.runs.stalled("agent-1", "quiet");

		const drawn = t.panels.length;

		vi.setSystemTime(Date.now() + 99 * MIN);
		await t.runs.late();

		const asked = t.panel()?.elements["wait-1"];

		expect(t.panels.length).toBe(drawn);
		expect(asked?.kind === "wait-row" ? asked.holder : "").not.toMatch(/late/);

		await t.runs.answered(1, { text: "carry on" });
		await t.runs.late();

		const after = t.panel()?.elements["wait-1"];

		expect(after?.kind === "wait-row" ? after.holder : "").not.toMatch(/late/);
	});
});
