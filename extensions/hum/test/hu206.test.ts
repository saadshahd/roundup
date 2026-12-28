import { describe, expect, it } from "vitest";
import type { Host } from "../src/host.ts";
import { askIssues } from "../src/issue-end.ts";
import { nextStep } from "../src/machine.ts";
import { kindOf, type Type } from "../src/type.ts";
import { landedIn } from "./panel.ts";
import { frame, setup, textsOf } from "./pr.ts";
import { step } from "./type-fixtures.ts";

const typeOf = (issue: "merged" | "filed", who: "Agent" | "GitHub" = "GitHub"): Type => ({
	name: "gh",
	end: "merged",
	steps: [
		step("ask", "Ask", "You"),
		step("issue", "Issue", "Agent", { optional: "Only when you ask for one", issue }),
		step("build", "Build", who),
		step("checks", "Checks", "GitHub", { fails: "build" }),
		step("review", "Review", "hum", { fails: "build" }),
		step("merge", "Merge", "hum"),
	],
});

type Pr = { number: number; state?: "OPEN" | "MERGED" | "CLOSED"; at: string; body: string; approved?: boolean };

type World = Record<number, { state?: "OPEN" | "CLOSED"; reason?: string | null; prs: Pr[] }>;

const standIn = (world: World) => {
	const queries: string[] = [];

	const gh = async (args: readonly string[]): Promise<string> => {
		queries.push(args.find((arg) => arg.startsWith("query=")) ?? "");

		const repository = Object.fromEntries(
			Object.entries(world).map(([issue, { state = "OPEN", reason = null, prs }]) => [
				`i${issue}`,
				{
					state,
					stateReason: reason,
					timelineItems: { nodes: prs.map(({ number, state: pr = "OPEN", at, body, approved }) => ({ source: { number, state: pr, createdAt: at, body, reviewDecision: approved === true ? "APPROVED" : null } })) },
				},
			]),
		);

		return JSON.stringify({ data: { repository } });
	};

	return { gh, queries, world };
};

const ISSUE = "https://github.com/o/r/issues/50";

const harness = (world: World, over: { issue?: "merged" | "filed"; todos?: number; filed?: number } = {}) => {
	const github = standIn(world);

	const filed = over.filed;
	const issues: Partial<Host> = { issues: (numbers) => askIssues(github.gh, numbers) };
	const host: Partial<Host> = filed === undefined ? issues : Object.assign({}, issues, { issueFiled: async () => filed });

	const t = setup({ todosAtOnce: 2, body: "Kind: gh", kinds: { gh: kindOf(typeOf(over.issue ?? "merged")) }, host });

	return { ...t, github };
};

const three = (at: number): Pr => {
	const pr = THREE[at];

	if (pr === undefined) throw new Error(`no PR ${at}`);

	return pr;
};

const waiting = async (t: ReturnType<typeof harness>, todo = 1, issue = ISSUE) => {
	await t.runs.owned(todo);
	await t.runs.reported({ agent: `agent-${t.spawns.length}`, event: "done", issue });
};

const ticks = async (t: ReturnType<typeof harness>, count: number) => {
	for (let tick = 0; tick < count; tick += 1) await t.runs.sweep();
};

const THREE: Pr[] = [
	{ number: 61, state: "MERGED", at: "2026-01-01T00:00:00Z", body: "Refs #50", approved: true },
	{ number: 62, at: "2026-01-02T00:00:00Z", body: "Refs #50" },
	{ number: 63, at: "2026-01-03T00:00:00Z", body: "Closes #50" },
];

describe("HU206", () => {
	it("hu206_the_issue_step_runs_only_when_asked", () => {
		const base = typeOf("merged");
		const kind = kindOf({ ...base, steps: [step("ask", "Ask", "You"), step("plan", "Plan", "Agent"), ...base.steps.slice(1)] });
		const reads = (skipped: string[]) => ({ touched: () => [], talks: false, skipped });

		expect(nextStep(kind, "plan", "done", reads([]))).toBe("issue");
		expect(nextStep(kind, "plan", "done", reads(["issue"]))).toBe("build");
	});

	it("hu206_one_gh_call_every_fifth_tick_for_all_waiting_todos", async () => {
		const t = harness({ 50: { prs: [] }, 51: { prs: [] } });

		await waiting(t, 1, ISSUE);
		await waiting(t, 2, "https://github.com/o/r/issues/51");
		await ticks(t, 4);

		expect(t.github.queries).toHaveLength(0);

		await ticks(t, 1);

		expect(t.github.queries).toHaveLength(1);
		expect(t.github.queries[0]).toContain("i50:");
		expect(t.github.queries[0]).toContain("i51:");

		await ticks(t, 5);

		expect(t.github.queries).toHaveLength(2);
	});

	it("hu206_no_waiting_todo_means_no_call", async () => {
		const t = harness({});

		await ticks(t, 10);

		expect(t.github.queries).toHaveLength(0);
	});

	it("hu206_the_newest_open_pr_is_linked", async () => {
		const t = harness({ 50: { prs: THREE } });

		await waiting(t);
		await ticks(t, 5);

		expect(t.calls.filter((call) => call.startsWith("link"))).toEqual(["link 1 #63 no-close"]);
		const path = Object.values(t.panel()?.elements ?? {}).flatMap((element) => (element.kind === "path" ? element.steps : []));

		expect(path.map((one) => one.note ?? "").join("\n")).toContain("Pull requests #61, #62, #63");
		expect(textsOf(t.panel())).toContain("GitHub is building Issue #50.");
	});

	it("hu206_github_builds_start_no_agent", async () => {
		const t = harness({ 50: { prs: [] } });

		await waiting(t);

		expect(t.spawns).toHaveLength(1);
	});

	it("hu206_the_answer_is_kept_and_a_todo_with_no_issue_is_built_by_hum", async () => {
		const t = harness({});

		await t.runs.owned(1);
		await t.runs.reported({ agent: "agent-1", event: "done" });

		expect(t.spawns).toHaveLength(2);
	});

	it("hu206_when_it_is_filed_ends_as_finished", async () => {
		const t = harness({}, { issue: "filed" });

		await waiting(t);

		expect(landedIn(t.panel())).toBe(1);
		expect(t.github.queries).toHaveLength(0);
	});

	it("hu206_a_foreign_pr_gets_no_action", async () => {
		const t = harness({ 50: { prs: THREE } });

		await waiting(t);
		await ticks(t, 5);

		const before = [t.calls.length, t.spawns.length, t.asks.length];

		await t.runs.pr(1, frame({ number: 63, state: "failed", failed: [{ name: "build", link: "https://ci" }] }));
		await t.runs.pr(1, frame({ number: 63, head: "h2", state: "changes", changes: ["https://r"] }));
		await t.runs.pr(1, frame({ number: 63, head: "h3", state: "closed" }));

		expect([t.calls.length, t.spawns.length, t.asks.length]).toEqual(before);
		expect(t.calls.some((call) => call.startsWith("bring") || call.startsWith("push"))).toBe(false);
	});

	it("hu206_ends_when_the_issue_is_closed_and_all_prs_ended", async () => {
		const t = harness({ 50: { prs: THREE } });
		const { world } = t.github;

		await waiting(t);
		await ticks(t, 5);
		world[50] = { state: "CLOSED", reason: "COMPLETED", prs: THREE.map((pr) => (pr.number === 62 ? { ...pr, state: "OPEN" as const } : { ...pr, state: "MERGED" as const, approved: true })) };
		await ticks(t, 5);

		expect(landedIn(t.panel())).toBe(0);

		world[50] = { state: "CLOSED", reason: "COMPLETED", prs: THREE.map((pr) => ({ ...pr, state: pr.number === 62 ? ("CLOSED" as const) : ("MERGED" as const), approved: true })) };
		await ticks(t, 5);

		expect(landedIn(t.panel())).toBe(1);
	});

	it("hu206_landed_only_if_all_were_approved", async () => {
		const t = harness({ 50: { state: "CLOSED", reason: "COMPLETED", prs: [{ ...three(0), approved: true }, { ...three(2), state: "MERGED", approved: false }] } });

		await waiting(t);
		await ticks(t, 5);

		expect(landedIn(t.panel())).toBe(0);
		expect(t.comments.join(" ")).toContain("Merged, not reviewed");
	});

	it("hu206_not_planned_or_no_merged_pr_comes_to_the_user", async () => {
		const planned = harness({ 50: { state: "CLOSED", reason: "NOT_PLANNED", prs: [{ ...three(0), state: "MERGED" }] } });

		await waiting(planned);
		await ticks(planned, 5);

		expect(planned.asks.at(-1)?.text).toContain("not planned");

		const none = harness({ 50: { state: "CLOSED", reason: "COMPLETED", prs: [] } });

		await waiting(none);
		await ticks(none, 5);

		expect(none.asks.at(-1)?.text).toContain("no pull request for it merged");
		expect(landedIn(none.panel())).toBe(0);
	});

	it("hu206_a_restart_between_filing_the_issue_and_saving_its_number_files_no_second", async () => {
		const t = harness({ 50: { prs: [] } }, { filed: 50 });

		await t.runs.owned(1);

		expect(t.spawns).toHaveLength(0);
		await ticks(t, 5);
		expect(t.github.queries[0]).toContain("i50:");
	});
});

const landing = (): Type => ({
	name: "gh",
	end: "merged",
	steps: [
		step("ask", "Ask", "You"),
		step("scenarios", "Scenarios", "Agent", { lands: true }),
		step("build", "Build", "Agent"),
		step("checks", "Checks", "GitHub", { fails: "build" }),
		step("review", "Review", "hum", { fails: "build" }),
		step("merge", "Merge", "hum"),
	],
});

const folder = (over: { github?: boolean } = {}) => {
	const published: string[] = [];
	const opened: string[] = [];
	const type = over.github === true ? { ...landing(), steps: landing().steps.map((one) => (one.id === "build" ? { ...one, who: "GitHub" as const } : one)) } : landing();

	const t = setup({
		todosAtOnce: 1,
		body: "Kind: gh",
		kinds: { gh: kindOf(type) },
		host: {
			checkCommand: async () => "true",
			runCheck: async () => ({ ok: true, out: "" }),
			publish: async (branch, as) => void published.push(`${branch}->${as}`),
			syncBase: async (base) => void opened.push(`sync ${base}`),
			bring: async (_branch, base) => (opened.push(`bring ${base}`), { conflicts: [] }),
		},
	});

	return { ...t, published, opened };
};

describe("HU206 a step's own PR", () => {
	it("hu206_a_folder_pr_goes_through_checks_review_merge", async () => {
		const t = folder();

		await t.runs.owned(1);
		await t.runs.reported({ agent: "agent-1", event: "done" });

		expect(t.published).toEqual(["hum/1->hum/1-scenarios"]);
		expect(t.calls).toContain("arm 7");
		expect(t.spawns).toHaveLength(1);

		await t.runs.pr(1, frame({ state: "waiting", passed: ["build"], approved: false }));

		const path = Object.values(t.panel()?.elements ?? {}).flatMap((element) => (element.kind === "path" ? element.steps : []));

		expect(path.find((one) => one.name === "Scenarios")?.note).toContain("Pull request #7");
		expect(path.find((one) => one.name === "Scenarios")?.note).toContain("review");
	});

	it("hu206_the_next_step_starts_on_the_new_base", async () => {
		const t = folder();

		await t.runs.owned(1);
		await t.runs.reported({ agent: "agent-1", event: "done" });
		await t.runs.pr(1, frame({ state: "merged", approved: true }));

		expect(t.opened).toEqual(["sync main", "bring main"]);
		expect(t.spawns).toHaveLength(2);
	});

	it("hu206_a_folder_pr_that_is_sent_back_runs_its_step_again", async () => {
		const t = folder();

		await t.runs.owned(1);
		await t.runs.reported({ agent: "agent-1", event: "done" });
		await t.runs.pr(1, frame({ state: "changes", changes: ["https://r"] }));

		expect(t.spawns).toHaveLength(2);
		expect(t.spawns[1]).toContain("A reviewer asked for changes on pull request #7");
		expect(t.opened).toEqual([]);
	});

	it("hu206_the_folder_pr_counts_for_the_end", async () => {
		const t = folder();

		await t.runs.owned(1);
		await t.runs.reported({ agent: "agent-1", event: "done" });
		await t.runs.pr(1, frame({ number: 7, state: "merged", approved: false }));
		await t.runs.reported({ agent: "agent-2", event: "done" });
		await t.runs.pr(1, frame({ number: 7, state: "merged", approved: true, passed: ["build", "checks", "review"] }));

		expect(landedIn(t.panel())).toBe(0);
		expect(t.comments.join(" ")).toContain("Merged, not reviewed");
	});

	it("hu206_the_folder_step_is_github_s_when_build_is", async () => {
		const t = folder({ github: true });

		await t.runs.owned(1);
		await t.runs.reported({ agent: "agent-1", event: "done", issue: ISSUE });

		expect(t.spawns).toHaveLength(1);
	});
});
