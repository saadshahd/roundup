import { describe, expect, it } from "vitest";
import { read } from "../src/audit/read.ts";
import { Type } from "../src/type.ts";
import { type Group, line, made, refused, run, stand } from "./audit-history.ts";

const THIS_PROJECT: Group[] = [
	{ n: 60, kind: "change" },
	{ n: 25, kind: "draft" },
	{ n: 15, kind: "find" },
];

const CHANGE = "Change: Ask, Issue?, Build and open a PR, Checks, Review, Merge";

const DRAFT = "Draft first: Ask, Draft, Pick, Issue, Build and open a PR, Checks, Review, Look at it in the App, Merge";

const FIND = "Find out: Ask, Look into it, Read it";

const valid = (result: Awaited<ReturnType<typeof run>>) => {
	expect(refused(result)).toEqual(result.types.map(() => undefined));

	for (const found of result.types) expect(Type.safeParse(found.type).success).toBe(true);
};

describe("hu207_this_projects_shape_yields_three_types", () => {
	it("Change, Draft first and Find out", async () => {
		const result = await run(made(THIS_PROJECT));

		expect(line(result)).toBe([CHANGE, DRAFT, FIND].join(" | "));
		expect(result.github).toBe(true);
		expect(result.tooLittle).toBe(false);
		expect(result.held.tried).toBe(10);
		valid(result);
	});
});

describe("hu207_a_recurring_skill_is_a_fourth_type", () => {
	const skilled: Group[] = [{ n: 40, kind: "change" }, { n: 20, kind: "change", skill: "tdd" }, { n: 25, kind: "draft" }, { n: 15, kind: "find" }];

	it("names the type after the skill with the group's steps and one Agent step that uses it", async () => {
		const result = await run(made(skilled));

		expect(result.types.map((found) => found.type.name)).toEqual(["Change", "tdd", "Draft first", "Find out"]);
		expect(line(result).split(" | ")[1]).toBe("tdd: Ask, Issue?, Use tdd, Build and open a PR, Checks, Review, Merge");
		valid(result);
	});

	it("hu207_a_draft_skill_makes_none", async () => {
		const result = await run(made([{ n: 40, kind: "change" }, { n: 30, kind: "draft", skill: "tdd", draftSkill: true }, { n: 15, kind: "find" }]));

		expect(result.types.map((found) => found.type.name)).toEqual(["Change", "Draft first", "Find out"]);
	});

	it("hu207_a_skill_that_would_starve_its_group_makes_none", async () => {
		const result = await run(made([{ n: 55, kind: "change", skill: "tdd" }, { n: 12, kind: "draft" }, { n: 12, kind: "find" }]));

		expect(result.types.map((found) => found.type.name)).toEqual(["Change", "Draft first", "Find out"]);
	});

	it("hu207_at_most_two_skill_types", async () => {
		const three: Group[] = [{ n: 30, kind: "change" }, { n: 24, kind: "change", skill: "a" }, { n: 20, kind: "change", skill: "b" }, { n: 14, kind: "change", skill: "c" }, { n: 12, kind: "find" }];
		const result = await run(made(three));

		expect(result.types.map((found) => found.type.name)).toEqual(["Change", "a", "b", "Find out"]);
	});
});

describe("hu207_no_drafts_yields_no_draft_first", () => {
	it("Change and Find out only", async () => {
		const result = await run(made([{ n: 70, kind: "change" }, { n: 20, kind: "find" }]));

		expect(line(result)).toBe([CHANGE, FIND].join(" | "));
		valid(result);
	});
});

describe("hu207_a_draft_is_draft_first", () => {
	it("drafts with no reply mark still yield Draft first, without a Look step", async () => {
		const result = await run(made([{ n: 60, kind: "change" }, { n: 25, kind: "draft", reply: false }, { n: 15, kind: "find" }]));

		expect(line(result).split(" | ")[1]).toBe("Draft first: Ask, Draft, Pick, Issue, Build and open a PR, Checks, Review, Merge");
		valid(result);
	});

	it("a pick Pad counts as Draft first, not Find out, and as not landed", async () => {
		const history = made([{ n: 1, kind: "draft", bare: true }, { n: 60, kind: "change" }, { n: 24, kind: "draft" }, { n: 15, kind: "find" }]);
		const { rows } = await read(stand(history).reads);
		const draft = (await run(history)).types[1];

		expect(rows[0]?.place).toBe("draft");
		expect((draft?.asks ?? 0) - (draft?.landed ?? 0)).toBe(1);
		expect(rows.length).toBe(100);
	});
});

describe("hu207_too_little_history_gives_change", () => {
	it("Change alone, marked as too little", async () => {
		const result = await run(made([{ n: 30, kind: "change" }, { n: 9, kind: "draft" }]));

		expect(line(result)).toBe("Change: Ask, Build and open a PR, Checks, Review, Merge");
		expect(result.tooLittle).toBe(true);
		valid(result);
	});
});

describe("hu207_without_github_drops_look_and_folder_prs", () => {
	it("a Project with no GitHub gives no Look step and no counts of landing", async () => {
		const result = await run(made(THIS_PROJECT), { github: "off" });

		expect(line(result)).toBe([CHANGE, DRAFT.replace(", Look at it in the App", ""), FIND].join(" | "));
		expect(result.github).toBe(false);
		expect(result.types.map((found) => found.landed)).toEqual([undefined, undefined, undefined]);
		valid(result);
	});

	it("a failed GitHub call is no error", async () => {
		const result = await run(made(THIS_PROJECT), { github: "down" });

		expect(result.github).toBe(false);
		expect(line(result)).not.toContain("Look at it");
	});

	it("a PR GitHub does not know counts as not merged", async () => {
		const result = await run(made(THIS_PROJECT), { github: "missing" });

		expect(result.types[0]?.merged).toBe(0);
		expect(result.types[0]?.withPr).toBeGreaterThan(0);
	});
});

describe("hu207_a_failed_call_leaves_asks_unplaced", () => {
	const failing = async () => ({ status: "failed" as const, calls: 2, answers: [] });

	it("Change and Draft first come from marks alone", async () => {
		const result = await run(made(THIS_PROJECT), { choose: failing });

		expect(line(result)).toBe([CHANGE, DRAFT].join(" | "));
		expect(result.placed).toBe(77);
		valid(result);
	});

	it("could-not-tell is placed and fits none", async () => {
		const result = await run(made([{ n: 60, kind: "change" }, { n: 25, kind: "draft" }, { n: 15, kind: "idle" }]), { choose: async (params) => ({ status: "answered", calls: 1, answers: params.items.map(() => ({ choice: null })) }) });

		expect(result.placed).toBe(90);
		expect(result.fitNone).toBe(13);
	});
});

describe("hu207_the_rest_go_to_the_model_20_at_a_time", () => {
	it("a call holds at most 20 asks, by id", async () => {
		const history = made([{ n: 45, kind: "idle" }]);
		const kept = stand(history);

		await read(kept.reads);

		expect(kept.choices.map((call) => call.items.length)).toEqual([20, 20, 5]);
		expect(kept.choices[0]?.items[0]).toEqual({ ask: "a0" });
		expect(kept.choices[0]?.choices.length).toBeLessThanOrEqual(24);
	});

	it("gives way between pages of asks", async () => {
		const kept = stand(made([{ n: 450, kind: "change" }]));

		await read(kept.reads);

		expect(kept.pages).toEqual([200, 200, 200, 200]);
		expect(kept.waits.n).toBe(3);
	});
});

describe("hu207_stops_at_15_calls", () => {
	it("sorts at most 300 asks and holds the count down to the last one sorted", async () => {
		const kept = stand(made([{ n: 400, kind: "idle" }]));
		const { rows } = await read(kept.reads);

		expect(kept.choices.length).toBe(15);
		expect(rows.length).toBe(300);
	});
});

describe("hu207_no_engine_still_reads_every_page", () => {
	it("450 asks are read in three pages and only the coded ones are placed", async () => {
		const kept = stand(made([{ n: 100, kind: "change" }, { n: 350, kind: "idle" }]), { choose: async () => ({ status: "no-engine", calls: 0, answers: [] }) });
		const { rows } = await read(kept.reads);

		expect(kept.pages.filter((limit) => limit === 200).length).toBeGreaterThanOrEqual(3);
		expect(rows.length).toBe(450);
	});
});

describe("hu207_github_is_asked_100_at_a_time", () => {
	it("150 PRs take two calls of at most 100", async () => {
		const kept = stand(made([{ n: 150, kind: "change" }]));

		await read(kept.reads);

		const sizes = kept.ghCalls.map((query) => query.match(/\bp\d+: /g)?.length ?? 0);

		expect(sizes.filter((size) => size > 0)).toEqual([100, 50]);
		expect(kept.ghCalls.filter((query) => /\bi\d+: /.test(query)).length).toBe(2);
	});
});

describe("hu207_audit_asked_for_nothing_calls_nothing", () => {
	it("building the reads makes no call", async () => {
		const { auditReads } = await import("../src/index.ts");
		const calls: string[] = [];
		const history = { read: async () => (calls.push("history"), { asks: [], engines: [] }) };
		const models = { choose: async () => (calls.push("models"), { status: "no-engine" as const, calls: 0, answers: [] }) };
		const { fakeDollar } = await import("./dollar.ts");

		auditReads(fakeDollar({ history, models, daemon: { ping: async () => (calls.push("ping"), { project: "/p" }) } }), history);

		expect(calls).toEqual([]);
	});
});

describe("hu207_github_runs_build_the_issues", () => {
	it("Build's who is GitHub", async () => {
		const result = await run(made([{ n: 60, kind: "change", byGithub: true }, { n: 25, kind: "draft" }, { n: 15, kind: "find" }]));
		const build = result.types[0]?.type.steps.find((step) => step.id === "build");

		expect(build?.who).toBe("GitHub");
		expect(result.types[1]?.type.steps.find((step) => step.id === "build")?.who).toBe("Agent");
		valid(result);
	});
});

describe("hu207_every_tenth_ask_is_held_out", () => {
	it("every tenth is in no count and fits are counted", async () => {
		const result = await run(made(THIS_PROJECT));

		expect(result.placed).toBe(90);
		expect(result.held.fit).toBe(result.held.tried);
	});
});
