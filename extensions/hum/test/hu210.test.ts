import { describe, expect, it } from "vitest";
import type { PathStep } from "../../../packages/contracts/generated/extension_board/PathStep";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import type { Choose } from "../../../packages/contracts/generated/choose/Choose";
import type { ChooseParams } from "../../../packages/contracts/generated/choose/ChooseParams";
import { RULES } from "../src/audit/steps.ts";
import { kindOf, mayBeSkipped, type Type } from "../src/type.ts";
import { frame, setup, type Setup, textsOf } from "./pr.ts";
import { step } from "./type-fixtures.ts";

const ask = step("ask", "Ask", "You");

const build = step("build", "Build and open a PR", "Agent");

const checks = step("checks", "Checks", "GitHub", { fails: "build" });

const review = step("review", "Review", "hum", { fails: "build" });

const merge = step("merge", "Merge", "hum");

const pad = step("pad", "Write a Pad", "Agent", { optional: "when the change is tiny" });

const plainType: Type = { name: "Skipper", end: "merged", steps: [ask, build, checks, review, merge] };

const ruledType: Type = { name: "Skipper", end: "merged", steps: [ask, build, pad, checks, review, merge] };

const options = (type: Type) => ({ kind: "typed" as const, kinds: { typed: kindOf(type) }, body: "Kind: typed" });

const pathOf = (panel: Panel | undefined, todo = 1): readonly PathStep[] => {
	const raw = panel?.elements[`wait-${todo}-path`];

	return raw?.kind === "path" ? raw.steps : [];
};

const named = (panel: Panel | undefined, name: string) => pathOf(panel).find((one) => one.name === name);

const chosen = (answer: "Yes" | "No" | "throw") => {
	const calls: ChooseParams[] = [];

	return {
		calls,
		host: {
			choose: async (params: ChooseParams): Promise<Choose> => {
				calls.push(params);

				if (answer === "throw") throw new Error("models are down");

				return { status: "answered", answers: [{ choice: answer }], calls: 1 };
			},
		},
	};
};

const started = async (type: Type, over: Setup = {}) => {
	const t = setup({ ...options(type), ...over });

	await t.runs.owned(1);

	return t;
};

const built = async (t: Awaited<ReturnType<typeof started>>) => {
	await t.runs.reported({ agent: "agent-1", event: "done" });
};

const reviewed = async (t: Awaited<ReturnType<typeof started>>, merged = frame({ state: "merged" })) => {
	await t.runs.pr(1, frame({ passed: ["ci"] }));
	await t.runs.pr(1, merged);
};

const facts = (panel: Panel | undefined, id = 1): Record<string, string> => {
	const element = panel?.elements[`wait-${id}-facts`];

	return element?.kind === "facts" ? Object.fromEntries(element.rows.map((row) => [row.label, row.value])) : {};
};

const texts = (t: Awaited<ReturnType<typeof started>>) => textsOf(t.panel());

const skipReview = async (t: Awaited<ReturnType<typeof started>>, why = "") => {
	await t.runs.skipAsk(1, "review");
	await t.runs.skipDo(1, "review", why);
};

const gh = (over: { approval?: boolean; checks?: string[]; state?: "open" | "merged" | "closed" } = {}) => ({
	needsApproval: async () => over.approval ?? false,
	requiredChecks: async () => ["ci", ...(over.checks ?? [])],
	prState: async () => over.state ?? "open",
	checkCommand: async () => "pnpm test",
	runCheck: async () => ({ ok: true, out: "ok" }),
});

const ONLY = "Only Hum's own review is skipped.";

describe("HU210", () => {
	it("hu210_a_rule_that_holds_skips_the_step", async () => {
		const m = chosen("Yes");
		const t = await started(ruledType, { host: m.host });

		await built(t);

		const skipped = named(t.panel(), "Write a Pad");

		expect(m.calls).toHaveLength(1);
		expect(skipped?.mark).toBe("skipped");
		expect(skipped).toMatchObject({ note: "When the change is tiny", at: { kind: "label", text: "Skipped by Hum" } });
		expect(t.spawns).toHaveLength(1);
	});

	it("hu210_no_unsure_or_failed_runs_the_step", async () => {
		for (const answer of ["No", "throw"] as const) {
			const m = chosen(answer);
			const t = await started(ruledType, { host: m.host });

			await built(t);

			expect(m.calls).toHaveLength(1);
			expect(named(t.panel(), "Write a Pad")?.mark).toBe("now");
			expect(t.spawns).toHaveLength(2);
		}

		const unsure = await started(ruledType, { host: { choose: async (): Promise<Choose> => ({ status: "answered", answers: [{ choice: null }], calls: 1 }) } });

		await built(unsure);

		expect(named(unsure.panel(), "Write a Pad")?.mark).toBe("now");
	});

	it("hu234_other_callers_ignore_a_reason_without_a_choice", async () => {
		const unsure = await started(ruledType, { host: { choose: async (): Promise<Choose> => ({ status: "answered", answers: [{ choice: null, reason: "unclear" }], calls: 1 }) } });

		await built(unsure);

		expect(named(unsure.panel(), "Write a Pad")?.mark).toBe("now");
	});

	it("hu210_look_settings_map_to_rules", () => {
		const look = step("look-app", "Look at it in the App", "You", { fails: "build" });
		const withLook = (one: typeof look) => kindOf({ ...plainType, steps: [ask, build, one, checks, review, merge] }).machine.states["look-app"]?.meta;

		expect(RULES.look).toBe("nobody asked to look at it");
		expect(withLook({ ...look, optional: RULES.look })?.rule).toBe(RULES.look);
		expect(withLook(look)?.rule).toBeUndefined();
		expect(kindOf(plainType).machine.states["look-app"]).toBeUndefined();
	});

	it("hu210_skip_shows_on_the_right_steps", async () => {
		const t = await started(ruledType, { host: chosen("No").host });

		await built(t);

		const shown = (name: string) => named(t.panel(), name)?.button?.label;
		const plain = kindOf({ ...plainType, steps: [ask, step("issue", "Issue", "Agent"), step("look", "Look into it", "Agent"), step("extra", "Extra", "You"), build, checks, review, merge] });

		expect(["Asked", "Build", "Pad", "Checks", "Merge"].map(shown)).toEqual([undefined, undefined, undefined, undefined, undefined]);
		expect(shown("Review")).toBe("Skip");
		expect(mayBeSkipped(step("issue", "Issue", "Agent"))).toBe(true);
		expect(mayBeSkipped(step("extra", "Extra", "You"))).toBe(true);
		expect(mayBeSkipped(step("review", "Review", "hum"))).toBe(true);
		expect(mayBeSkipped(step("draft", "Draft", "Agent"))).toBe(false);
		expect(mayBeSkipped(step("look", "Look into it", "Agent"))).toBe(false);
		expect(mayBeSkipped(step("gh", "Checks", "GitHub", { optional: "when tiny" }))).toBe(false);
		expect(plain.machine.states.issue?.meta?.skippable).toBe(true);
		expect(plain.machine.states.look?.meta?.skippable).toBeUndefined();
	});

	it("hu210_skip_takes_a_reason", async () => {
		const t = await started(plainType);

		await t.runs.skipAsk(1, "review");

		expect(Object.values(t.panel()?.elements ?? {}).some((one) => one.kind === "input" && one.label === "Why? Shown on the path")).toBe(true);
		expect(named(t.panel(), "Review")?.button).toBeUndefined();

		await t.runs.skipDo(1, "review", "  tiny edit ");

		expect(named(t.panel(), "Review")).toMatchObject({ mark: "skipped", note: "tiny edit", at: { kind: "label", text: "Skipped by you" } });

		const empty = await started(plainType);

		await skipReview(empty);

		expect(named(empty.panel(), "Review")?.note).toBe("No reason given");
	});

	it("hu210_put_it_back_until_passed", async () => {
		const t = await started(plainType, { host: gh() });

		await skipReview(t, "tiny");

		expect(named(t.panel(), "Review")?.button?.label).toBe("Put it back");

		await t.runs.putBack(1, "review");

		expect(named(t.panel(), "Review")).toMatchObject({ mark: "next", button: { label: "Skip" } });

		await skipReview(t, "tiny");
		await built(t);
		await t.runs.pr(1, frame({ passed: ["ci"] }));
		await t.runs.pr(1, frame({ passed: ["ci"] }));

		expect(named(t.panel(), "Review")?.button).toBeUndefined();
		await t.runs.putBack(1, "review");
		expect(named(t.panel(), "Review")?.mark).toBe("skipped");
	});

	it("hu210_the_review_warning", async () => {
		const t = await started(plainType, { host: gh({ approval: true }) });

		await t.runs.skipAsk(1, "review");

		expect(texts(t).some((one) => one.includes("The Todo will end as “Merged, not reviewed”, never as landed.") && one.includes("GitHub asks for a review on main, so the merge comes to you."))).toBe(true);

		const plain = await started(plainType, { host: gh() });

		await plain.runs.skipAsk(1, "review");

		expect(texts(plain)).toContain("The Todo will end as “Merged, not reviewed”, never as landed.");
	});

	it("hu210_a_required_approval_holds_merge_with_you", async () => {
		const t = await started(plainType, { host: gh({ approval: true }) });

		await skipReview(t, "tiny");
		await built(t);
		await t.runs.pr(1, frame({ passed: ["ci"] }));

		expect(t.calls).not.toContain("arm 7");
		expect(t.asks.at(-1)?.choices).toEqual(["I merged it"]);
		expect(t.asks.at(-1)?.text).toContain("#7");
	});

	it("hu210_i_merged_it_reads_the_pr", async () => {
		const states = ["open" as const, "merged" as const];
		const t = await started(plainType, { host: { ...gh({ approval: true }), prState: async () => states.shift() ?? "merged" } });

		await skipReview(t);
		await built(t);
		await t.runs.pr(1, frame({ passed: ["ci"] }));
		await t.runs.reply(1, { choice: "I merged it" });

		expect(t.asks.at(-1)?.text).toContain("still open");
		expect(t.asks.at(-1)?.choices).toEqual(["I merged it"]);

		await t.runs.reply(1, { choice: "I merged it" });

		expect(texts(t)).toContain("Merged, not reviewed");
	});

	it("hu210_review_check_keeps_auto_merge", async () => {
		const t = await started(plainType, { host: gh({ approval: true, checks: ["review"] }) });

		await t.runs.skipAsk(1, "review");

		expect(texts(t).some((one) => one.includes("GitHub still reviews this PR.") && one.includes(ONLY))).toBe(true);

		await t.runs.skipDo(1, "review", "");
		await built(t);
		await t.runs.pr(1, frame({ passed: ["ci", "review"] }));
		await t.runs.pr(1, frame({ state: "merged", passed: ["ci", "review"] }));

		expect(t.calls).toContain("arm 7");
		expect(t.store.get(1)?.landed).toBe(true);
	});

	it("hu210_will_it_land_says_no", async () => {
		const t = await started(plainType, { host: gh() });

		await skipReview(t);
		await built(t);
		await t.runs.pr(1, frame({ passed: ["ci"] }));

		expect(facts(t.panel()).Odds).toBe("Blocked");
	});

	it("hu210_a_github_approval_makes_it_land", async () => {
		const t = await started(plainType, { host: gh({ approval: true }) });

		await skipReview(t);
		await built(t);
		await t.runs.pr(1, frame({ passed: ["ci"], approved: true }));

		expect(facts(t.panel())["Will it land?"]).not.toBe("No. It will end as “Merged, not reviewed”.");

		await t.runs.pr(1, frame({ state: "merged", approved: true }));

		expect(t.store.get(1)?.landed).toBe(true);
	});

	it("hu210_no_approval_needed_merges_not_reviewed", async () => {
		const t = await started(plainType, { host: gh() });

		await skipReview(t);
		await built(t);
		await reviewed(t);

		expect(t.calls).toContain("arm 7");
		expect(texts(t)).toContain("Merged, not reviewed");
		expect(t.store.get(1)?.landed).not.toBe(true);
	});

	it("hu210_a_skip_never_changes_the_type", async () => {
		const t = await started(plainType);
		const before = JSON.stringify(kindOf(plainType));

		await skipReview(t, "tiny");

		expect(JSON.stringify(kindOf(plainType))).toBe(before);
		expect(t.store.get(1)?.run?.skipped).toEqual(["review"]);
		expect(t.store.get(1)?.run?.kind).toBe("typed");
	});
});

describe("hu210_the_path_looks_as_drawn", () => {
	it("hu210_steps_ahead_say_who_and_when_they_are_skipped", async () => {
		const t = await started(ruledType);
		const pad = named(t.panel(), "Write a Pad");

		expect(pad?.note).toContain("Skipped when");
		expect(named(t.panel(), "Review")).toMatchObject({ button: { label: "Skip" } });
		expect(named(t.panel(), "Review")?.at).toBeUndefined();
		expect(named(t.panel(), "Checks")?.at).toBeUndefined();
	});

	it("hu210_skip_asks_side_by_side_and_names_the_step", async () => {
		const t = await started(plainType);

		await t.runs.skipAsk(1, "review");

		const els = t.panel()?.elements ?? {};

		expect(Object.values(els).find((one) => one.kind === "action-bar" && one.children.length === 2)).toMatchObject({ kind: "action-bar" });
		expect(Object.values(els).filter((one) => one.kind === "button").map((one) => (one.kind === "button" ? one.label : ""))).toEqual(expect.arrayContaining(["Skip Review", "Keep it"]));
	});

	it("hu210_a_skipped_step_shows_who_at_the_right_and_put_it_back_under_the_reason", async () => {
		const t = await started(plainType);

		await skipReview(t, "tiny edit");

		expect(named(t.panel(), "Review")).toMatchObject({ mark: "skipped", note: "tiny edit", at: { kind: "label", text: "Skipped by you" }, button: { label: "Put it back", after: "note" } });
	});

	it("hu210_merge_says_the_todo_ends_unreviewed_after_a_skipped_review", async () => {
		const t = await started(plainType);

		await skipReview(t, "tiny edit");

		expect(named(t.panel(), "Merge")?.note).toContain("Then the Todo ends as “Merged, not reviewed”");
	});
});

describe("hu157_the_accepted_types_own_names", () => {
	it("hu157_accepted_type_names", async () => {
		const names = ["Write a Pad", "Look into it", "Read it"];
		const t = await started({ ...ruledType, steps: [ask, step("look", "Look into it", "Agent"), pad, step("read", "Read it", "You"), build, checks, review, merge] });

		expect(names.every((name) => named(t.panel(), name) !== undefined)).toBe(true);
	});

	it("hu157_no_accepted_type_keeps_six_names", async () => {
		const t = await started({ ...ruledType, steps: [ask, build, checks, review, merge] });
		const steps = t.panel()?.elements ? Object.values(t.panel()?.elements ?? {}).flatMap((one) => (one.kind === "path" ? one.steps.map((s) => s.name) : [])) : [];

		expect(steps.every((name) => !["Your pick", "Write a Pad", "Look into it", "Read it", "Look at it in the App"].includes(name))).toBe(true);
	});
});

