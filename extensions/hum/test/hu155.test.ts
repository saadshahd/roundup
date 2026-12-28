import { describe, expect, it } from "vitest";
import { buttonsOf, landedIn, rowsOf } from "./panel.ts";
import { failed, frame, setup } from "./pr.ts";

describe("HU155", () => {
	it("hu155_an_opened_pr_is_moving_not_stuck", async () => {
		const t = setup();

		await t.follow();

		expect(t.calls).toEqual(["push hum/1", "open hum/1->main", "arm 7", "link 1 #7"]);
		expect(t.asks).toEqual([]);
		expect(rowsOf(t.panel())[0]?.chip).toBe("hum");
	});

	it("hu155_an_open_pr_takes_no_place", async () => {
		const t = setup();

		await t.follow();
		await t.runs.owned(2);

		expect(t.spawns).toHaveLength(2);
	});

	it("hu155_waiting_does_nothing", async () => {
		const t = setup();

		await t.follow();
		await t.runs.pr(1, frame());

		expect(t.spawns).toHaveLength(1);
		expect(t.asks).toEqual([]);
	});

	it("hu155_failed_starts_the_fix_step_with_the_checks", async () => {
		const t = setup();

		await t.follow();
		await t.runs.pr(1, failed());

		expect(t.spawns[1]).toContain("FIX");
		expect(t.spawns[1]).toContain("- build: https://ci/build");

		await t.fix();

		expect(t.calls.filter((call) => call === "push hum/1")).toHaveLength(2);
		expect(t.calls.filter((call) => call.startsWith("open"))).toHaveLength(1);
		expect(t.asks).toEqual([]);
	});

	it("hu155_changes_starts_the_fix_step_with_the_review_link", async () => {
		const t = setup();

		await t.follow();
		await t.runs.pr(1, frame({ state: "changes", changes: ["https://r/u"] }));

		expect(t.spawns[1]).toContain("FIX");
		expect(t.spawns[1]).toContain("https://r/u");
	});

	it("hu155_behind_merges_the_base_with_no_agent", async () => {
		const t = setup();

		await t.follow();
		await t.runs.pr(1, frame({ state: "behind" }));

		expect(t.calls.slice(-2)).toEqual(["bring main", "push hum/1"]);
		expect(t.spawns).toHaveLength(1);
		expect(t.asks).toEqual([]);
	});

	it("hu155_conflicts_start_the_fix_step_when_git_stops", async () => {
		const t = setup();

		await t.follow();
		t.state.conflicts = ["src/a.ts"];
		await t.runs.pr(1, frame({ state: "conflicts" }));

		expect(t.spawns[1]).toContain("src/a.ts");
		expect(t.calls.filter((call) => call === "push hum/1")).toHaveLength(1);
	});

	it("hu155_closed_asks_run_again_or_stop", async () => {
		const t = setup();

		await t.follow();
		await t.runs.pr(1, frame({ state: "closed" }));

		expect(t.asks).toEqual([{ id: 1, text: "PR #7 was closed without a merge", choices: ["Run again", "Stop"] }]);

		await t.runs.answered(1, { choice: "Run again" });

		expect(t.calls.filter((call) => call.startsWith("open"))).toHaveLength(2);
		expect(t.calls.filter((call) => call === "push hum/1")).toHaveLength(2);
	});

	it("hu155_a_fix_step_waits_for_a_place", async () => {
		const t = setup();

		await t.follow();
		await t.runs.owned(2);
		await t.runs.pr(1, failed());

		expect(t.spawns).toHaveLength(2);

		await t.runs.reported({ agent: "agent-2", event: "approve" });

		expect(t.spawns).toHaveLength(3);
		expect(t.spawns[2]).toContain("FIX");
	});

	it("hu155_the_fix_cap_holds_across_pr_fixes", async () => {
		const t = setup();

		await t.follow();

		for (const head of ["a", "b", "c"]) {
			await t.runs.pr(1, failed(head));
			await t.fix();
		}

		expect(t.asks).toEqual([]);

		await t.runs.pr(1, failed("d"));

		expect(t.asks[0]?.text).toContain("fix runs since your last answer");
	});

	it("hu155_a_kind_with_no_fix_step_asks", async () => {
		const t = setup({ kind: "plain" });

		await t.runs.owned(1);
		await t.runs.reported({ agent: "agent-1", event: "done" });
		await t.runs.pr(1, failed());

		expect(t.asks.at(-1)?.choices).toEqual(["Run again", "Stop"]);
		expect(t.spawns).toHaveLength(1);
	});

	it("hu155_one_action_per_state_of_a_head", async () => {
		const t = setup();

		await t.follow();
		await t.runs.pr(1, failed());
		await t.fix();
		await t.runs.pr(1, failed());

		expect(t.spawns).toHaveLength(3);
	});

	it("hu155_an_unchanged_branch_asks", async () => {
		const t = setup();

		await t.follow();
		await t.runs.pr(1, failed());
		t.state.head = "h1";
		await t.runs.reported({ agent: "agent-2", event: "done" });
		await t.runs.reported({ agent: "agent-3", event: "approve" });

		expect(t.asks.at(-1)?.choices).toEqual(["Run again", "Stop"]);
		expect(t.asks.at(-1)?.text).toContain("left the branch as it was");
	});

	it("hu155_an_open_question_holds_back_action", async () => {
		const t = setup();

		await t.follow();
		await t.runs.pr(1, frame({ state: "closed" }));
		await t.runs.pr(1, failed());

		expect(t.spawns).toHaveLength(1);
		expect(t.asks).toHaveLength(1);
	});

	it("hu155_merged_or_closed_takes_the_question_away", async () => {
		const t = setup();

		await t.follow();
		await t.runs.pr(1, frame({ state: "closed" }));
		await t.runs.pr(1, frame({ state: "merged", approved: true }));

		expect(buttonsOf(t.panel(), "wait-1").map((button) => button.label)).toEqual(["Clear"]);
		expect(t.calls).not.toContain("complete 1");
	});

	it("hu155_an_old_question_follows_the_present_state", async () => {
		const run = { kind: "loop", state: "merging", talks: true, log: ["run" as const], fixRuns: [], entered: "merging", held: "stuck" as const, why: "pull request #7 is open, waiting for its checks" };
		const saved = { run, ask: { text: "Pull request #7 is open.", choices: ["Run again", "Stop"], cap: undefined } };
		const open = setup({ owned: [1], saved: { 1: saved } });
		const done = setup({ owned: [1], saved: { 1: saved } });

		await open.runs.restore();
		await open.runs.pr(1, failed());

		expect(open.spawns[0]).toContain("FIX");
		expect(open.calls).toContain("take-back 1");

		await done.runs.restore();
		await done.runs.pr(1, frame({ state: "merged", approved: true }));

		expect(landedIn(done.panel())).toBe(1);
	});

	it("hu155_missing_labels_go_in_one_comment", async () => {
		const t = setup({ labels: ["go", "ship"] });

		await t.follow();

		expect(t.comments).toHaveLength(1);
		expect(t.comments[0]).toContain("go, ship");
	});

	it("hu155_stop_says_the_pr_can_still_merge", async () => {
		const t = setup();

		await t.follow();
		await t.runs.halted(1);

		expect(t.comments.at(-1)).toContain("Pull request #7 is still open and can still merge");
	});

	it("hu155_what_stuck_still_sticks", async () => {
		const t = setup({ refusePush: true });

		await t.follow();

		expect(t.asks).toHaveLength(1);
		expect(t.asks[0]?.choices).toEqual(["Run again", "Stop"]);
		expect(t.asks[0]?.text).toContain("remote refused the push");
	});

	it("hu155_landing_has_stop_while_a_pr_is_open", async () => {
		const t = setup();

		await t.follow();

		expect(buttonsOf(t.panel(), "wait-1").map((button) => button.label)).toEqual(["Stop"]);
	});
});
