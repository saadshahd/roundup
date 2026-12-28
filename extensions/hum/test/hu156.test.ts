import { describe, expect, it } from "vitest";
import { landedIn } from "./panel.ts";
import { frame, setup, textsOf } from "./pr.ts";

const merged = (over = {}) => frame({ state: "merged", ...over });

const UNREVIEWED = "Merged, not reviewed";

describe("HU156", () => {
	it("hu156_a_github_review_lands_it", async () => {
		const t = setup({ patches: ["p", "q"] });

		await t.follow();
		await t.runs.pr(1, merged({ approved: true }));

		expect(landedIn(t.panel())).toBe(1);
		expect(t.comments).toEqual([]);
		expect(t.store.get(1)?.landed).toBe(true);
	});

	it("hu156_the_review_check_lands_it", async () => {
		const t = setup({ patches: ["p", "q"] });

		await t.follow();
		await t.runs.pr(1, merged({ passed: ["review"] }));

		expect(landedIn(t.panel())).toBe(1);
	});

	it("hu156_review_check_is_read_from_hum_json", async () => {
		const t = setup({ patches: ["p", "q"], reviewCheck: "gate" });

		await t.follow();
		await t.runs.pr(1, merged({ passed: ["review"] }));

		expect(textsOf(t.panel())).toContain(UNREVIEWED);

		const other = setup({ patches: ["p", "q"], reviewCheck: "gate" });

		await other.follow();
		await other.runs.pr(1, merged({ passed: ["gate"] }));

		expect(landedIn(other.panel())).toBe(1);
	});

	it("hu156_the_own_review_lands_it_by_patch_id", async () => {
		const t = setup();

		await t.follow();
		await t.runs.pr(1, merged());

		expect(landedIn(t.panel())).toBe(1);
		expect(t.comments).toEqual([]);
	});

	it("hu156_a_changed_patch_is_not_approved", async () => {
		const t = setup({ patches: ["p", "p", "q"] });

		await t.follow();
		await t.runs.pr(1, merged());

		expect(landedIn(t.panel())).toBe(0);
		expect(textsOf(t.panel())).toContain(UNREVIEWED);
	});

	it("hu156_no_approval_ends_merged_not_reviewed", async () => {
		const t = setup({ patches: ["p", "q"] });

		await t.follow();
		await t.runs.pr(1, merged());

		expect(textsOf(t.panel())).toContain(UNREVIEWED);
		expect(landedIn(t.panel())).toBe(0);
	});

	it("hu156_a_kind_with_no_review_step_ends_merged_not_reviewed", async () => {
		const t = setup({ kind: "plain" });

		await t.runs.owned(1);
		await t.runs.reported({ agent: "agent-1", event: "done" });
		await t.runs.pr(1, merged());

		expect(textsOf(t.panel())).toContain(UNREVIEWED);
		expect(landedIn(t.panel())).toBe(0);
	});

	it("hu156_one_comment_and_no_question", async () => {
		const t = setup({ patches: ["p", "q"] });

		await t.follow();
		await t.runs.pr(1, merged());

		expect(t.store.get(1)?.unreviewed).toBe(true);
		expect(t.comments).toHaveLength(1);
		expect(t.comments[0]).toContain(UNREVIEWED);
		expect(t.asks).toEqual([]);
		expect(t.calls).not.toContain("complete 1");
	});

	it("hu156_no_pr_base_lands_on_this_mac", async () => {
		const t = setup({ requiresPr: false });

		await t.follow();

		expect(t.calls).toEqual(["complete 1"]);
		expect(landedIn(t.panel())).toBe(1);
		expect(textsOf(t.panel())).toContain("No pull request: main does not need one");
	});

	it("hu156_no_pr_base_without_approval_ends_unreviewed", async () => {
		const t = setup({ requiresPr: false, kind: "plain" });

		await t.runs.owned(1);
		await t.runs.reported({ agent: "agent-1", event: "done" });

		expect(t.calls).toEqual(["complete 1"]);
		expect(landedIn(t.panel())).toBe(0);
		expect(textsOf(t.panel())).toContain(UNREVIEWED);
		expect(t.comments).toHaveLength(1);
	});

	it("hu156_a_local_only_landing_is_not_ended", async () => {
		const t = setup({ requiresPr: false });

		t.state.refusePush = true;
		await t.follow();

		expect(t.calls).toEqual(["complete 1"]);
	});
});
