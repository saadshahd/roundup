import { describe, expect, it } from "vitest";
import type { Saved } from "../src/saved.ts";
import { kindOf } from "../src/type.ts";
import { setup, type Setup, textsOf } from "./pr.ts";
import { change, draftFirst, findOut } from "./type-fixtures.ts";

const kinds = { Change: kindOf(change), "Draft first": kindOf(draftFirst), "Find out": kindOf(findOut) };

const versions = { "Change@1": kinds.Change, "Draft first@1": kinds["Draft first"], "Find out@1": kinds["Find out"] };

type From = "Change" | "Draft first" | "Find out";

const AT = { Change: "build", "Draft first": "build", "Find out": "look" } as const;

const holding = (from: From, extra: Partial<NonNullable<Saved["run"]>> = {}): Saved => ({ run: { kind: from, version: 1, state: AT[from], talks: true, log: ["run"], fixRuns: [], agent: "agent-0", branch: "hum/1", pick: { by: "hum", why: "It reads like a change." }, ...extra } });

const gh = (over: Setup & { readonly pr?: "open" | "merged" } = {}) => {
	const events: string[] = [];
	const { pr = "open", ...rest } = over;

	const host: NonNullable<Setup["host"]> = {
		...rest.host,
		disarmAutoMerge: async (number) => void events.push(`disarm ${number}`),
		prState: async (number) => (events.push(`read ${number}`), pr),
		draftPr: async (number) => void events.push(`draft ${number}`),
		readyPr: async (number) => void events.push(`ready ${number}`),
		closePr: async (number) => void events.push(`close ${number}`),
		send: async (agent) => void events.push(`end-turn ${agent}`),
		stop: async (agent) => void events.push(`stop ${agent}`),
	};

	return { events, t: setup({ kinds, versions, body: "", ...rest, host }) };
};

const CASES = [
	{ from: "Change", to: "Draft first" },
	{ from: "Draft first", to: "Find out" },
	{ from: "Find out", to: "Change" },
] as const;

describe("HU212", () => {
	for (const { from, to } of CASES) {
		it(`hu212_a_change_stops_the_agent_and_keeps_the_work: ${from} to ${to} before a PR`, async () => {
			const { events, t } = gh({ owned: [1], saved: { 1: holding(from) } });

			await t.runs.restore();
			await t.runs.answered(1, { choice: to });

			expect(events).toEqual(["end-turn agent-0", "stop agent-0"]);
			expect(t.spawns).toHaveLength(1);
			expect(t.store.get(1)?.run).toMatchObject({ kind: to, branch: "hum/1" });
			expect(textsOf(t.panel()).join("\n")).not.toContain("PR:");
		});

		it(`hu212_the_line_names_the_pick: ${from} to ${to}`, async () => {
			const { t } = gh({ owned: [1], saved: { 1: holding(from) } });

			await t.runs.restore();
			await t.runs.answered(1, { choice: to });

			expect(textsOf(t.panel())).toContain(`You chose it. Hum had picked ${from}.`);
		});

		it(`hu212_auto_merge_is_disarmed_first: ${from} to ${to} with a PR open`, async () => {
			const { events, t } = gh({ owned: [1], saved: { 1: holding(from, { pr: { number: 7 } }) } });

			await t.runs.restore();
			await t.runs.answered(1, { choice: to });

			expect(events.slice(0, 2)).toEqual(["disarm 7", "read 7"]);
			expect(events.includes("draft 7")).toBe(to === "Draft first");
			expect(t.store.get(1)?.run).toMatchObject({ kind: to, pr: { number: 7 } });
			expect(t.spawns).toHaveLength(1);
		});

		it(`hu212_an_already_merged_pr_ends_the_todo: ${from} to ${to} with a PR that merges now`, async () => {
			const { events, t } = gh({ pr: "merged", owned: [1], saved: { 1: holding(from, { pr: { number: 7 } }) } });

			await t.runs.restore();
			await t.runs.answered(1, { choice: to });

			expect(events).toEqual(["disarm 7", "read 7"]);
			expect(t.spawns).toHaveLength(0);
			expect(t.store.get(1)).toMatchObject({ unreviewed: true });
			expect(t.store.get(1)?.run?.kind).toBe(from);
		});
	}

	it("hu212_a_change_stops_the_agent_and_keeps_the_work: the old Agent's report is ignored", async () => {
		const { t } = gh({ owned: [1], saved: { 1: holding("Change") } });

		await t.runs.restore();
		await t.runs.answered(1, { choice: "Find out" });

		expect(await t.runs.reported({ agent: "agent-0", event: "done" })).toHaveProperty("deny");
		expect(t.store.get(1)?.run?.state).toBe("look");
	});

	it("hu212_the_issue_is_not_filed_again_and_build_goes_on", async () => {
		const { t } = gh({ owned: [1], saved: { 1: holding("Find out", { pr: { number: 7 }, issue: { number: 9 } }) } });

		await t.runs.restore();
		await t.runs.answered(1, { choice: "Change" });

		expect(t.store.get(1)?.run).toMatchObject({ state: "build", pr: { number: 7 }, issue: { number: 9 } });
		expect(t.spawns).toHaveLength(1);
	});

	it("hu212_only_draft_first_makes_a_draft_pr", async () => {
		const { events, t } = gh({ owned: [1], saved: { 1: holding("Draft first", { pr: { number: 7 }, issue: { number: 9 }, changed: { from: "Change", pr: 7, drafted: true, made: [] } }) } });

		await t.runs.restore();
		await t.runs.answered(1, { choice: "Change" });

		expect(events).not.toContain("draft 7");
		expect(events).toContain("ready 7");
	});

	it("hu212_build_says_it_goes_on_from_the_pr_and_work_made_is_rows", async () => {
		const { t } = gh({ owned: [1], saved: { 1: holding("Find out", { pr: { number: 7 } }) } });

		await t.runs.restore();
		await t.runs.answered(1, { choice: "Change" });

		const els = Object.values(t.panel()?.elements ?? {});
		const path = els.find((one) => one.kind === "path");
		const build = path?.kind === "path" ? path.steps.find((one) => one.note === "Goes on from" && one.note_link?.text === "#7") : undefined;

		expect(build).toBeDefined();
		expect(build?.link).toBeUndefined();
		expect(els.some((one) => one.kind === "facts" && one.rows.some((row) => row.label === "PR" && row.link?.text === "#7" && row.value === "The build goes on from it."))).toBe(true);
	});

	it("hu239_a_changed_midway_pr_is_a_link_with_no_follow_line", async () => {
		const { t } = gh({ owned: [1], saved: { 1: holding("Find out", { pr: { number: 7 } }) } });

		await t.runs.restore();
		await t.runs.answered(1, { choice: "Change" });

		const els = Object.values(t.panel()?.elements ?? {});

		expect(els.some((one) => one.kind === "facts" && one.rows.some((row) => row.label === "PR" && row.link?.text === "#7"))).toBe(true);
		expect(JSON.stringify(t.panel())).not.toMatch(/is open; hum follows it until it ends/);
	});

	it("hu212_work_already_made_says_each_row", async () => {
		const toDraft = gh({ owned: [1], saved: { 1: holding("Change", { pr: { number: 7 } }) } });
		const toFind = gh({ owned: [1], saved: { 1: holding("Change", { pr: { number: 7 } }) } });
		const toOther = gh({ owned: [1], saved: { 1: holding("Find out", { pr: { number: 7 } }) } });
		const nothing = gh({ owned: [1], saved: { 1: { ...holding("Change", { agent: undefined }), ask: { text: "Which one?", choices: ["Yes"], cap: undefined } } } });

		await Promise.all([toDraft.t, toFind.t, toOther.t, nothing.t].map((t) => t.runs.restore()));
		await toDraft.t.runs.answered(1, { choice: "Draft first" });
		await toFind.t.runs.answered(1, { choice: "Find out" });
		await toOther.t.runs.answered(1, { choice: "Change" });
		await nothing.t.runs.answered(1, { choice: "Find out" });

		const lines = (made: ReturnType<typeof gh>) => made.t.store.get(1)?.run?.changed?.made;

		expect(lines(toDraft)).toEqual(["PR #7: Turns into a draft PR and waits. The build goes on from it after your pick.", "Its review: No longer counts: a changed PR is reviewed again.", "Its Agent: Stops after this turn. A new Agent makes the draft."]);
		expect(lines(toFind)).toEqual(["PR #7: Stays open and nobody merges it. Hum asks you to keep or close it once you have the answer.", "Its Agent: Stops after this turn. A new Agent looks into it."]);
		expect(lines(toOther)).toEqual(["PR #7: The build goes on from it.", "Its review: Counts until the PR changes.", "Its Agent: Stops after this turn. A new Agent goes on."]);
		expect(lines(nothing)).toEqual([]);
		expect(Object.values(toDraft.t.panel()?.elements ?? {}).some((one) => one.kind === "heading" && one.text === "Work already made")).toBe(true);
	});

	it("hu212_skips_carry_over", async () => {
		const { t } = gh({ owned: [1], saved: { 1: holding("Change", { skipped: ["review", "pad"], skips: { review: { by: "you", why: "small" } } }) } });

		await t.runs.restore();
		await t.runs.answered(1, { choice: "Draft first" });

		expect(t.store.get(1)?.run?.skipped).toEqual(["review"]);
	});

	it("hu212_keep_or_close_after_find_out", async () => {
		const first = gh({ owned: [1], saved: { 1: holding("Change", { pr: { number: 7 } }) } });

		await first.t.runs.restore();
		await first.t.runs.answered(1, { choice: "Find out" });
		await first.t.runs.reported({ agent: "agent-1", event: "done" });
		await first.t.runs.reported({ agent: "agent-2", event: "done" });
		await first.t.runs.answered(1, { choice: first.t.asks.at(-1)?.choices[0] ?? "" });

		expect(first.t.asks.at(-1)?.choices).toEqual(["Keep it open", "Close it"]);

		const again = gh({ owned: [1], saved: Object.fromEntries(first.t.store) });

		await again.t.runs.restore();
		await again.t.runs.answered(1, { choice: "Close it" });

		expect(again.events).toEqual(["read 7", "close 7"]);
		expect(again.t.calls).toContain("complete 1");

		const kept = gh({ owned: [1], saved: Object.fromEntries(first.t.store) });

		await kept.t.runs.restore();
		await kept.t.runs.answered(1, { choice: "Keep it open" });

		expect(kept.events).toEqual(["read 7"]);
		expect(kept.t.calls).toContain("complete 1");
	});

	it("hu212_a_split_todo_with_parts_cannot_change", async () => {
		const { events, t } = gh({ owned: [1], saved: { 1: holding("Change", { parts: [{ id: 2, title: "part", body: "", blockers: [] }] }) } });

		await t.runs.restore();
		await t.runs.answered(1, { choice: "Find out" });

		const segments = Object.values(t.panel()?.elements ?? {}).find((element) => element.kind === "segments");

		expect(events).toEqual([]);
		expect(segments).toMatchObject({ off: true });
		expect(textsOf(t.panel())).toContain("Its parts are at work.");
	});
});
