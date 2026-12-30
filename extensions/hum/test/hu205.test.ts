import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import type { PathStep } from "../../../packages/contracts/generated/extension_board/PathStep";
import { createRuns, type Host, type Library } from "../src/run.ts";
import { frame, failed, setup } from "./pr.ts";
import { loadLibrary } from "../src/library.ts";
import { NONE, oddsOf } from "../src/rows.ts";
import { kindOf, type Type } from "../src/type.ts";
import type { Saved, Tally } from "../src/saved.ts";
import { change, draftFirst, findOut, step } from "./type-fixtures.ts";

const built = async (t: ReturnType<typeof setup>) => {
	await t.runs.owned(1);
	await t.runs.reported({ agent: "agent-1", event: "done" });
};

type Spawned = { id: string; name: string; prompt: string; engine?: string | undefined; model?: string | undefined };

type HarnessOptions = {
	kinds: Record<string, ReturnType<typeof kindOf>>;
	requiresPr?: boolean;
	requiredChecks?: string[];
	checkOk?: boolean;
	todosAtOnce?: number;
	draftPath?: string;
	draftExists?: boolean;
	saved?: Record<number, Saved>;
	owned?: number[];
	todos?: Record<number, { title: string; body: string; refs?: string[]; blocked?: boolean }>;
	pads?: Record<string, string>;
	roles?: Record<string, string>;
};

const makeHarness = (opts: HarnessOptions) => {
	const calls: string[] = [];
	const asks: { id: number; text: string; choices: readonly string[] }[] = [];
	const comments: { id: number; body: string }[] = [];
	const spawns: Spawned[] = [];
	const panels: Panel[] = [];
	const store = new Map<number, Saved>(Object.entries(opts.saved ?? {}).map(([id, saved]) => [Number(id), saved]));

	const todos = new Map<number, { title: string; body: string; refs: string[]; blocked?: boolean }>(
		Object.entries(opts.todos ?? {}).map(([id, todo]) => [Number(id), { refs: [], ...todo }]),
	);

	const pads = new Map<string, string>(Object.entries(opts.pads ?? {}));
	const conflicts: string[] = [];
	const tally: Tally = {};

	const state = {
		head: "h1",
		patch: "p1",
		conflicts,
		checkOk: opts.checkOk ?? true,
		draftExists: opts.draftExists ?? true,
		draftPath: opts.draftPath,
		requiredChecks: opts.requiredChecks ?? [],
		requiresPr: opts.requiresPr ?? true,
		tally,
		nextTodo: 10,
	};

	const host: Host = {
		todo: async (id) => {
			const found = todos.get(id);

			return found === undefined
				? { id, title: `Todo ${id}`, body: "Kind: Change", refs: [] }
				: { id, title: found.title, body: found.body, refs: found.refs, blocked: found.blocked };
		},
		pad: async (ref) => pads.get(ref) ?? "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: opts.todosAtOnce ?? 1, runCap: 99 }),
		spawn: async (params) => {
			const id = `agent-${spawns.length + 1}`;

			spawns.push({ id, name: params.name, prompt: params.prompt, engine: params.engine, model: params.model });
			calls.push(`spawn ${params.name}`);

			return { id };
		},
		ask: async (params) => void asks.push(params),
		send: async (agent, text) => void calls.push(`send ${agent}:${text}`),
		has: async () => false,
		complete: async (id) => void calls.push(`complete ${id}`),
		handToUser: async (id) => void calls.push(`hand ${id}`),
		takeBack: async (id) => void calls.push(`take-back ${id}`),
		comment: async (id, body) => void comments.push({ id, body }),
		stop: async () => undefined,
		commit: async (branch) => void calls.push(`commit ${branch}`),
		openPr: async (pr) => {
			calls.push(`open ${pr.branch}->${pr.base}`);

			return { number: 7 };
		},
		armAutoMerge: async (number) => void calls.push(`arm ${number}`),
		land: async () => {
			calls.push("land");

			return { merged: true };
		},
		base: async () => "main",
		requiresPr: async () => state.requiresPr,
		requiredChecks: async () => state.requiredChecks,
		checkCommand: async () => "pnpm test",
		runCheck: async (req) => {
			calls.push(`check ${req.command} ${req.onBase ? "base" : req.branch}`);

			return { ok: state.checkOk, out: state.checkOk ? "ok" : "boom" };
		},
		push: async (branch) => void calls.push(`push ${branch}`),
		pushBase: async (base) => void calls.push(`pushBase ${base}`),
		head: async () => state.head,
		bring: async (_branch, base) => {
			calls.push(`bring ${base}`);

			return { conflicts: state.conflicts };
		},
		tally: { read: async () => state.tally, write: async (next) => void (state.tally = next) },
		prLink: async (number) => `https://github.com/o/r/pull/${number}`,
		linkPr: async (id, number, closes) => void calls.push(`link ${id} #${number}${closes === false ? " no-close" : ""}`),
		patchId: async () => state.patch,
		draftPath: async () => state.draftPath,
		draftExists: async () => state.draftExists,
		show: async (panel) => void panels.push(panel),
		owned: async () => opts.owned ?? [],
		load: async (id) => store.get(id),
		save: async (id, record) => void (record === undefined ? store.delete(id) : store.set(id, record)),
		parts: {
			create: async (part) => {
				const id = state.nextTodo++;

				todos.set(id, { title: part.title, body: part.body, refs: [] });
				calls.push(`part-create ${id}`);

				return id;
			},
			block: async (whole, ids) => {
				const found = todos.get(whole);

				if (found !== undefined) found.blocked = true;

				calls.push(`block ${whole}:${ids.join(",")}`);
			},
			own: async (id) => void calls.push(`own ${id}`),
			list: async () => new Map(),
		},
	};

	const library: Library = {
		kinds: opts.kinds,
		roles: opts.roles ?? {
			issue: "FILE ISSUE",
			draft: "DRAW DRAFT",
			look: "LOOK INTO IT",
			pad: "WRITE A PAD",
			build: "BUILD CHANGE",
			review: "REVIEW CHANGE",
			polish: "POLISH CHANGE",
			"use-skill": "USE SKILL",
			"extra-agent": "EXTRA AGENT",
		},
	};

	const runs = createRuns(host, library);
	const lastAgent = () => spawns.at(-1)?.id ?? "";
	const lastAsk = () => asks.at(-1);

	const pathOfTodo = (todo: number): readonly PathStep[] => {
		const panel = panels.at(-1);

		if (panel === undefined) return [];

		const raw = panel.elements[`wait-${todo}-path`];

		return raw?.kind === "path" ? raw.steps : [];
	};

	return { runs, calls, asks, comments, spawns, panels, store, state, todos, pads, lastAgent, lastAsk, pathOfTodo };
};

const withEngine = (type: Type, engine: string): Type => ({
	...type,
	steps: type.steps.map((one) => (one.who === "Agent" || one.id === "review" ? { ...one, engine } : one)),
});

describe("hu205_each_step_does_what_its_row_says", () => {
	it("runs Issue, Build, Checks, Review, and Merge on a Change type with Reviewer naming and PR head", async () => {
		const t = makeHarness({
			kinds: { Change: kindOf(change) },
			requiredChecks: ["ci"],
			todos: { 1: { title: "Fix bug", body: "Kind: Change" } },
		});

		await t.runs.owned(1);
		expect(t.spawns.at(-1)?.prompt).toContain("FILE ISSUE");

		await t.runs.reported({ agent: t.lastAgent(), event: "done", issue: "42", note: "Filed #42" });
		expect(t.spawns.at(-1)?.prompt).toContain("BUILD CHANGE");
		expect(t.spawns.at(-1)?.prompt).toContain("Filed #42");
		expect(t.spawns.at(-1)?.prompt).toContain("Issue 42.");

		await t.runs.reported({ agent: t.lastAgent(), event: "done" });
		expect(t.calls).toContain("open hum/1->main");
		expect(t.calls).toContain("link 1 #7 no-close");
		expect(t.calls).not.toContain("arm 7");
		expect(t.store.get(1)?.run?.waitingChecks).toBe(true);

		await t.runs.pr(1, frame({ passed: ["ci"] }));
		expect(t.spawns.at(-1)?.name).toBe("#1 Reviewer");
		expect(t.spawns.at(-1)?.prompt).toContain("REVIEW CHANGE");
		expect(t.spawns.at(-1)?.prompt).toContain("pull request #7 at head h1");

		await t.runs.reported({ agent: t.lastAgent(), event: "approve" });
		expect(t.calls).toContain("arm 7");
	});

	it("runs a user-added Agent step with its prompt and Todo text", async () => {
		const custom: Type = {
			name: "Custom",
			end: "answer",
			steps: [
				step("ask", "Ask", "You"),
				step("look", "Look into it", "Agent"),
				step("extra-agent", "Check docs", "Agent", { prompt: "Check the docs carefully." }),
				step("read", "Read it", "You", { fails: "look" }),
			],
		};

		const t = makeHarness({
			kinds: { Custom: kindOf(custom) },
			todos: { 1: { title: "Check", body: "Kind: Custom" } },
			roles: { look: "LOOK", "extra-agent": "Check the docs carefully." },
		});

		await t.runs.owned(1);
		await t.runs.reported({ agent: t.lastAgent(), event: "done", note: "Read foo.ts" });
		expect(t.spawns.at(-1)?.prompt).toContain("Check the docs carefully.");
		expect(t.spawns.at(-1)?.prompt).toContain("Read foo.ts");
	});
});

describe("hu205_ask_is_not_a_second_asked_step", () => {
	it("shows Asked once at the start of the path, never a second Ask step", async () => {
		const t = makeHarness({
			kinds: { Change: kindOf(change) },
			todos: { 1: { title: "Feature", body: "Kind: Change" } },
		});

		await t.runs.owned(1);
		const names = t.pathOfTodo(1).map((one) => one.name);

		expect(names.filter((name) => name === "Ask")).toHaveLength(0);
		expect(names.filter((name) => name === "Asked")).toHaveLength(1);
	});
});

describe("hu205_build_opens_the_pr_and_arms_nothing", () => {
	it("opens and links the PR at Build without closing the Todo and without arming auto-merge", async () => {
		const t = makeHarness({
			kinds: { Change: kindOf(change) },
			requiredChecks: ["ci"],
			todos: { 1: { title: "Ship it", body: "Kind: Change" } },
		});

		await t.runs.owned(1);
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });

		expect(t.calls).toContain("push hum/1");
		expect(t.calls).toContain("open hum/1->main");
		expect(t.calls).toContain("link 1 #7 no-close");
		expect(t.calls).not.toContain("arm 7");
	});

	it("opens nothing where the base needs no PR", async () => {
		const t = setup({ kind: "typed", requiresPr: false });

		await built(t);

		expect(t.calls.some((call) => call.startsWith("open"))).toBe(false);
	});
});

describe("hu205_checks_wait_for_required_checks_or_run_the_command", () => {
	it("waits on required checks by PR frames and takes no running place", async () => {
		const t = makeHarness({
			kinds: { Change: kindOf(change) },
			todosAtOnce: 1,
			requiredChecks: ["ci"],
			todos: {
				1: { title: "First", body: "Kind: Change" },
				2: { title: "Second", body: "Kind: Change" },
			},
		});

		await t.runs.owned(1);
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });

		expect(t.store.get(1)?.run?.waitingChecks).toBe(true);
		expect(t.calls.some((call) => call.startsWith("check "))).toBe(false);

		await t.runs.owned(2);
		expect(t.spawns.some((one) => one.name.startsWith("#2 "))).toBe(true);

		await t.runs.pr(1, frame({ passed: [] }));
		expect(t.store.get(1)?.run?.waitingChecks).toBe(true);

		await t.runs.pr(1, frame({ passed: ["ci"] }));
		expect(t.store.get(1)?.run?.waitingChecks).toBeUndefined();
	});

	it("runs the check command when the base has no required checks", async () => {
		const t = makeHarness({
			kinds: { Change: kindOf(change) },
			requiredChecks: [],
			todos: { 1: { title: "Local checks", body: "Kind: Change" } },
		});

		await t.runs.owned(1);
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });

		expect(t.calls).toContain("check pnpm test hum/1");
		expect(t.spawns.at(-1)?.name).toBe("#1 Reviewer");
	});
});

describe("hu205_merge_arms_auto_merge", () => {
	it("arms the PR Build opened and opens no second one", async () => {
		const t = makeHarness({
			kinds: { Change: kindOf(change) },
			requiredChecks: ["ci"],
			todos: { 1: { title: "Arm me", body: "Kind: Change" } },
		});

		await t.runs.owned(1);
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });
		expect(t.calls).not.toContain("arm 7");

		await t.runs.pr(1, frame({ passed: ["ci"] }));
		await t.runs.reported({ agent: t.lastAgent(), event: "approve" });

		expect(t.calls.filter((call) => call.startsWith("open"))).toHaveLength(1);
		expect(t.calls).toContain("arm 7");
		expect(t.calls.indexOf("open hum/1->main")).toBeLessThan(t.calls.indexOf("arm 7"));
	});

	it("lands locally where the base needs no PR", async () => {
		const t = makeHarness({
			kinds: { Change: kindOf(change) },
			requiresPr: false,
			todos: { 1: { title: "Local land", body: "Kind: Change" } },
		});

		await t.runs.owned(1);
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });
		await t.runs.reported({ agent: t.lastAgent(), event: "approve" });

		expect(t.calls).toContain("land");
		expect(t.calls).not.toContain("arm 7");
	});
});

describe("hu205_a_you_step_buttons_and_text", () => {
	it("uses Use this draft, Looks right, and Done, sending text to fails or the step before", async () => {
		const withAppLook: Type = {
			name: "WithLook",
			end: "merged",
			steps: [
				step("ask", "Ask", "You"),
				step("draft", "Draft", "Agent"),
				step("pick", "Pick", "You", { fails: "draft" }),
				step("build", "Build and open a PR", "Agent"),
				step("checks", "Checks", "GitHub", { fails: "build" }),
				step("review", "Review", "hum", { fails: "build" }),
				step("look-app", "Look at it in the App", "You", { fails: "you" }),
				step("extra-you", "Confirm", "You", { fails: "build" }),
				step("merge", "Merge", "hum"),
			],
		};

		const t = makeHarness({
			kinds: { WithLook: kindOf(withAppLook) },
			requiredChecks: [],
			draftPath: "/repo/.git/hum/draft.html",
			todos: { 1: { title: "Look flow", body: "Kind: WithLook" } },
		});

		await t.runs.owned(1);
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });
		expect(t.lastAsk()?.choices).toEqual(["Use this draft"]);

		await t.runs.reply(1, { text: "make it darker" });
		expect(t.spawns.at(-1)?.prompt).toContain("DRAW DRAFT");
		expect(t.spawns.at(-1)?.prompt).toContain("make it darker");

		await t.runs.reported({ agent: t.lastAgent(), event: "done" });
		await t.runs.reply(1, { choice: "Use this draft" });
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });
		await t.runs.reported({ agent: t.lastAgent(), event: "approve" });
		expect(t.lastAsk()?.choices).toEqual(["Looks right"]);

		await t.runs.reply(1, { text: "review missed edge case" });
		expect(t.spawns.at(-1)?.name).toBe("#1 Reviewer");
		await t.runs.reported({ agent: t.lastAgent(), event: "approve" });
		await t.runs.reply(1, { choice: "Looks right" });
		expect(t.lastAsk()?.choices).toEqual(["Done"]);
	});
});

describe("hu205_next_steps_get_the_report", () => {
	it("shows the note and Pad ref on Read it", async () => {
		const t = makeHarness({
			kinds: { FindOut: kindOf(findOut) },
			todos: { 1: { title: "Why slow", body: "Kind: FindOut" } },
		});

		await t.runs.owned(1);
		await t.runs.reported({ agent: t.lastAgent(), event: "done", note: "It polls too often." });
		await t.runs.reported({ agent: t.lastAgent(), event: "done", file: "roundup://pad/42" });

		expect(t.lastAsk()?.text).toContain("It polls too often.");
		expect(t.lastAsk()?.text).toContain("roundup://pad/42");
		expect(t.lastAsk()?.choices).toEqual(["Done"]);
	});
});

describe("hu205_a_report_survives_a_restart", () => {
	it("keeps the handed report in the saved run so a restarted hum's next prompt holds it", async () => {
		const first = makeHarness({
			kinds: { Change: kindOf(change) },
			todos: { 1: { title: "Fix bug", body: "Kind: Change" } },
		});

		await first.runs.owned(1);
		await first.runs.reported({ agent: first.lastAgent(), event: "done", issue: "42", note: "Filed the Issue.", file: "roundup://pad/7" });

		const saved = first.store.get(1);

		expect(saved?.run?.handed).toEqual([expect.objectContaining({ note: "Filed the Issue.", issue: "42", file: "roundup://pad/7" })]);

		const second = makeHarness({
			kinds: { Change: kindOf(change) },
			owned: [1],
			saved: saved === undefined ? {} : { 1: saved },
			todos: { 1: { title: "Fix bug", body: "Kind: Change" } },
		});

		await second.runs.restore();
		await second.runs.reported({ agent: first.lastAgent(), event: "done", note: "Built it." });

		const prompt = second.spawns.at(-1)?.prompt ?? "";

		expect(prompt).toContain("Earlier steps reported");
		expect(prompt).toContain("Filed the Issue.");
		expect(prompt).toContain("Issue 42.");
		expect(prompt).toContain("File roundup://pad/7.");
	});
});

describe("hu205_shipped_prompts_exist_under_new_names", () => {
	it("ships the six role files with the exact section 4 wording", () => {
		const library = loadLibrary();

		const expected = {
			"file-issue": "File one Issue for what the user asked. Use their words, name what must be true when it is done, and attach the approved draft if there is one.",
			"draw-draft": "Draw what the user asked for as one clickable page on real data. Use the skills the ask names and keep the App's look. Check that the page opens without an error, then show it.",
			"look-into": "Answer the question. Read the source of each fact in this run, never from memory, and say what you could not check.",
			"write-pad": "Write the answer as a Pad: the verdict in the first line, the evidence below it.",
			"folder-pr": "Write only what has to change in <folder> before the build, and leave the rest for the build.",
			"use-skill": "Use the skill <name> on this Todo, and say what it changed or found.",
		};

		for (const [name, text] of Object.entries(expected)) {
			expect(library.roles[name]?.trim()).toBe(text);
			expect(readFileSync(new URL(`../defaults/roles/${name}.md`, import.meta.url), "utf8").trim()).toBe(text);
		}
	});
});

describe("hu205_a_late_agent_step_reruns_checks_and_review", () => {
	it("commits, pushes, reruns Checks and Review, and skips the late Agent step on the second pass", async () => {
		const late: Type = {
			name: "Late",
			end: "merged",
			steps: [
				step("ask", "Ask", "You"),
				step("build", "Build and open a PR", "Agent"),
				step("checks", "Checks", "GitHub", { fails: "build" }),
				step("review", "Review", "hum", { fails: "build" }),
				step("polish", "Polish", "Agent"),
				step("merge", "Merge", "hum"),
			],
		};

		const t = makeHarness({
			kinds: { Late: kindOf(late) },
			requiredChecks: [],
			todos: { 1: { title: "Polish it", body: "Kind: Late" } },
		});

		await t.runs.owned(1);
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });
		await t.runs.reported({ agent: t.lastAgent(), event: "approve" });
		expect(t.spawns.at(-1)?.prompt).toContain("POLISH CHANGE");

		const pushesBefore = t.calls.filter((call) => call === "push hum/1").length;
		const checksBefore = t.calls.filter((call) => call === "check pnpm test hum/1").length;

		t.state.head = "h2";
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });

		expect(t.calls.filter((call) => call === "push hum/1").length).toBe(pushesBefore + 1);
		expect(t.calls.filter((call) => call === "check pnpm test hum/1").length).toBe(checksBefore + 1);
		expect(t.spawns.at(-1)?.name).toBe("#1 Reviewer");

		const polishCount = t.spawns.filter((one) => one.prompt.includes("POLISH CHANGE")).length;

		await t.runs.reported({ agent: t.lastAgent(), event: "approve" });
		expect(t.spawns.filter((one) => one.prompt.includes("POLISH CHANGE")).length).toBe(polishCount);
		expect(t.calls).toContain("arm 7");
	});
});

describe("hu205_the_pr_link_stands_on_build", () => {
	it("places the PR link on Build instead of Merge for a typed Todo", async () => {
		const t = makeHarness({
			kinds: { Change: kindOf(change) },
			requiredChecks: ["ci"],
			todos: { 1: { title: "Link place", body: "Kind: Change" } },
		});

		await t.runs.owned(1);
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });

		const steps = t.pathOfTodo(1);
		const buildStep = steps.find((one) => one.name === "Build");
		const mergeStep = steps.find((one) => one.name === "Merge");

		expect(buildStep?.link).toEqual({ text: "#7", url: "https://github.com/o/r/pull/7" });
		expect(mergeStep?.link).toBeUndefined();
	});
});

describe("hu205_fails_is_the_fix_step", () => {
	it("routes failed checks to the fails step with the failing output", async () => {
		const t = makeHarness({
			kinds: { Change: kindOf(change) },
			requiredChecks: ["ci"],
			todos: { 1: { title: "Failed check", body: "Kind: Change" } },
		});

		await t.runs.owned(1);
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });

		await t.runs.pr(1, failed("h1"));
		expect(t.spawns.at(-1)?.prompt).toContain("BUILD CHANGE");
		expect(t.spawns.at(-1)?.prompt).toContain("The failing check's output");

		t.state.head = "h2";
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });
		await t.runs.pr(1, frame({ head: "h2", passed: ["ci"] }));
		expect(t.spawns.at(-1)?.name).toBe("#1 Reviewer");
		expect(t.spawns.at(-1)?.prompt).not.toContain("The failing check's output");
	});

	it("routes changes to the fails step and merges base on behind with no Agent", async () => {
		const t = makeHarness({
			kinds: { Change: kindOf(change) },
			requiredChecks: ["ci"],
			todos: { 1: { title: "Changes", body: "Kind: Change" } },
		});

		await t.runs.owned(1);
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });
		await t.runs.pr(1, frame({ passed: ["ci"] }));
		await t.runs.reported({ agent: t.lastAgent(), event: "approve" });

		const spawnsBeforeBehind = t.spawns.length;

		await t.runs.pr(1, frame({ head: "h1", state: "behind" }));
		expect(t.calls).toContain("bring main");
		expect(t.spawns.length).toBe(spawnsBeforeBehind);

		await t.runs.pr(1, frame({ head: "h1", state: "changes", changes: ["https://github.com/o/r/pull/7#r1"] }));
		expect(t.spawns.at(-1)?.prompt).toContain("BUILD CHANGE");
	});

	it("routes conflicts while bringing base to the fails step", async () => {
		const t = makeHarness({
			kinds: { Change: kindOf(change) },
			requiredChecks: ["ci"],
			todos: { 1: { title: "Conflicts", body: "Kind: Change" } },
		});

		await t.runs.owned(1);
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });
		await t.runs.pr(1, frame({ passed: ["ci"] }));
		await t.runs.reported({ agent: t.lastAgent(), event: "approve" });

		t.state.conflicts = ["a.ts"];
		await t.runs.pr(1, frame({ head: "h1", state: "behind" }));
		expect(t.spawns.at(-1)?.prompt).toContain("BUILD CHANGE");
		expect(t.spawns.at(-1)?.prompt).toContain("a.ts");
	});
});

describe("hu205_a_changed_head_asks_for_review_again", () => {
	it("clears approval and returns to Review when the head moves after approval", async () => {
		const t = makeHarness({
			kinds: { Change: kindOf(change) },
			requiredChecks: ["ci"],
			todos: { 1: { title: "Moved head", body: "Kind: Change" } },
		});

		await t.runs.owned(1);
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });
		await t.runs.pr(1, frame({ passed: ["ci"] }));
		await t.runs.reported({ agent: t.lastAgent(), event: "approve" });

		const reviewsBefore = t.spawns.filter((one) => one.name === "#1 Reviewer").length;

		t.state.head = "h2";
		await t.runs.pr(1, frame({ head: "h2", passed: ["ci"] }));

		expect(t.spawns.filter((one) => one.name === "#1 Reviewer").length).toBe(reviewsBefore + 1);
		expect(t.store.get(1)?.run?.reviewedHead).toBeUndefined();
	});
});

describe("hu205_read_it_ends_as_finished", () => {
	it("completes the Todo as finished without tallying it", async () => {
		const t = makeHarness({
			kinds: { FindOut: kindOf(findOut) },
			todos: { 1: { title: "Answer", body: "Kind: FindOut" } },
		});

		await t.runs.owned(1);
		await t.runs.reported({ agent: t.lastAgent(), event: "done", note: "42" });
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });
		await t.runs.reply(1, { choice: "Done" });

		expect(t.calls).toContain("complete 1");
		expect(t.state.tally).toEqual({});
		expect(t.store.get(1)?.landed).toBe(true);
	});
});

describe("hu205_find_out_says_nothing_to_land", () => {
	it("gives a Find out Todo no odds", () => {
		expect(oddsOf({ ...NONE, kind: kindOf(findOut), name: "Find out" })).toBeUndefined();
	});
});

describe("hu205_the_draft_is_in_the_git_folder", () => {
	it("names the draft path in the prompt and on the path step", async () => {
		const t = makeHarness({
			kinds: { DraftFirst: kindOf(draftFirst) },
			draftPath: "/repo/.git/hum/draft.html",
			todos: { 1: { title: "Drafted", body: "Kind: DraftFirst" } },
		});

		await t.runs.owned(1);
		expect(t.spawns.at(-1)?.prompt).toContain("/repo/.git/hum/draft.html");

		await t.runs.reported({ agent: t.lastAgent(), event: "done" });
		const pickStep = t.pathOfTodo(1).find((one) => one.name === "Your pick");

		expect(pickStep?.file).toEqual({ text: "Draft", path: "/repo/.git/hum/draft.html" });
		expect(pickStep?.note ?? "").not.toContain("/repo/.git/hum/draft.html");
		expect(t.lastAsk()?.text).not.toContain("/repo/.git/hum/draft.html");
	});
});

describe("hu205_a_lost_draft_is_asked_again_with_no_round", () => {
	it("re-asks Draft without adding a draft round when the draft file is gone on entering or answering Pick", async () => {
		const t = makeHarness({
			kinds: { DraftFirst: kindOf(draftFirst) },
			draftPath: "/repo/.git/hum/draft.html",
			draftExists: false,
			todos: { 1: { title: "Lost draft", body: "Kind: DraftFirst" } },
		});

		await t.runs.owned(1);
		expect(t.store.get(1)?.run?.visits?.draft).toBe(1);

		await t.runs.reported({ agent: t.lastAgent(), event: "done" });
		expect(t.spawns).toHaveLength(2);
		expect(t.spawns.at(-1)?.prompt).toContain("DRAW DRAFT");
		expect(t.store.get(1)?.run?.visits?.draft).toBe(1);

		t.state.draftExists = true;
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });
		expect(t.lastAsk()?.choices).toEqual(["Use this draft"]);

		t.state.draftExists = false;
		await t.runs.reply(1, { choice: "Use this draft" });
		expect(t.spawns).toHaveLength(3);
		expect(t.store.get(1)?.run?.visits?.draft).toBe(1);
	});
});

describe("hu205_restart_and_engines_and_split", () => {
	it("restores each new wait without spawning a second PR or dropping the run", async () => {
		const first = makeHarness({
			kinds: { Change: kindOf(change) },
			requiredChecks: ["ci"],
			todos: { 1: { title: "Wait checks", body: "Kind: Change" } },
		});

		await first.runs.owned(1);
		await first.runs.reported({ agent: first.lastAgent(), event: "done" });
		await first.runs.reported({ agent: first.lastAgent(), event: "done" });

		const savedChecks = first.store.get(1);

		expect(savedChecks?.run?.waitingChecks).toBe(true);

		const restoredChecks = makeHarness({
			kinds: { Change: kindOf(change) },
			requiredChecks: ["ci"],
			owned: [1],
			saved: savedChecks === undefined ? {} : { 1: savedChecks },
			todos: { 1: { title: "Wait checks", body: "Kind: Change" } },
		});

		await restoredChecks.runs.restore();
		expect(restoredChecks.spawns).toHaveLength(0);
		expect(restoredChecks.calls.some((call) => call.startsWith("open"))).toBe(false);

		await restoredChecks.runs.pr(1, frame({ passed: ["ci"] }));
		expect(restoredChecks.spawns.at(-1)?.name).toBe("#1 Reviewer");

		const pickHarness = makeHarness({
			kinds: { "Draft first": kindOf(draftFirst) },
			draftPath: "/repo/.git/hum/draft.html",
			draftExists: false,
			owned: [1],
			saved: {
				1: {
					run: { kind: "Draft first", state: "pick", talks: true, log: ["run"], fixRuns: [], draft: "/repo/.git/hum/draft.html", visits: { draft: 1, pick: 1 } },
					ask: { text: "Pick", choices: ["Use this draft"], cap: undefined },
				},
			},
			todos: { 1: { title: "Lost on restart", body: "Kind: Draft first" } },
		});

		await pickHarness.runs.restore();
		expect(pickHarness.spawns.at(-1)?.prompt).toContain("DRAW DRAFT");
		expect(pickHarness.store.get(1)?.run?.visits?.draft).toBe(1);

		const readHarness = makeHarness({
			kinds: { "Find out": kindOf(findOut) },
			owned: [1],
			saved: {
				1: {
					run: { kind: "Find out", state: "read", talks: true, log: ["run"], fixRuns: [], handed: [{ step: "look", note: "Kept note" }] },
					ask: { text: "Read it\nKept note", choices: ["Done"], cap: undefined },
				},
			},
			todos: { 1: { title: "Read on restart", body: "Kind: Find out" } },
		});

		await readHarness.runs.restore();
		await readHarness.runs.reply(1, { choice: "Done" });
		expect(readHarness.calls).toContain("complete 1");
	});

	it.each(["claude-code", "agy"])("runs Change, Draft first, and Find out to completion on %s", async (engine) => {
		const c = makeHarness({
			kinds: { Change: kindOf(withEngine(change, engine)) },
			requiredChecks: ["ci"],
			todos: { 1: { title: "C", body: "Kind: Change" } },
		});

		await c.runs.owned(1);
		await c.runs.reported({ agent: c.lastAgent(), event: "done" });
		await c.runs.reported({ agent: c.lastAgent(), event: "done" });
		await c.runs.pr(1, frame({ passed: ["ci"] }));
		await c.runs.reported({ agent: c.lastAgent(), event: "approve" });
		await c.runs.pr(1, frame({ state: "merged", approved: true }));
		expect(c.spawns.every((one) => one.engine === engine)).toBe(true);
		expect(c.store.get(1)?.landed).toBe(true);

		const d = makeHarness({
			kinds: { DraftFirst: kindOf(withEngine(draftFirst, engine)) },
			requiredChecks: ["ci"],
			draftPath: "/repo/.git/hum/draft.html",
			todos: { 1: { title: "D", body: "Kind: DraftFirst" } },
		});

		await d.runs.owned(1);
		await d.runs.reported({ agent: d.lastAgent(), event: "done" });
		await d.runs.reply(1, { choice: "Use this draft" });
		await d.runs.reported({ agent: d.lastAgent(), event: "done" });
		await d.runs.reported({ agent: d.lastAgent(), event: "done" });
		await d.runs.pr(1, frame({ passed: ["ci"] }));
		await d.runs.reported({ agent: d.lastAgent(), event: "approve" });
		await d.runs.pr(1, frame({ state: "merged", approved: true }));
		expect(d.spawns.every((one) => one.engine === engine)).toBe(true);
		expect(d.store.get(1)?.landed).toBe(true);

		const f = makeHarness({
			kinds: { FindOut: kindOf(withEngine(findOut, engine)) },
			todos: { 1: { title: "F", body: "Kind: FindOut" } },
		});

		await f.runs.owned(1);
		await f.runs.reported({ agent: f.lastAgent(), event: "done", note: "Found" });
		await f.runs.reported({ agent: f.lastAgent(), event: "done" });
		await f.runs.reply(1, { choice: "Done" });
		expect(f.spawns.every((one) => one.engine === engine)).toBe(true);
		expect(f.calls).toContain("complete 1");
	});

	it("returns a split Todo to Checks, Review, and Merge after its parts finish", async () => {
		const t = makeHarness({
			kinds: { Change: kindOf(change) },
			todosAtOnce: 3,
			requiredChecks: [],
			todos: { 1: { title: "Big change", body: "Kind: Change", refs: ["pad-1"] } },
			pads: { "pad-1": JSON.stringify({ parts: [{ title: "Part A", body: "First part." }, { title: "Part B", body: "Second part." }] }) },
		});

		await t.runs.owned(1);
		await t.runs.reported({ agent: t.lastAgent(), event: "done" });
		await t.runs.reported({ agent: t.lastAgent(), event: "needs-split" });

		expect(t.calls).toContain("part-create 10");
		expect(t.calls).toContain("part-create 11");
		expect(t.calls).toContain("block 1:10,11");
		expect(t.store.get(1)?.run?.state).toBe("parting");

		for (const partId of [10, 11]) {
			await t.runs.owned(partId);
			const issueAgent = t.spawns.findLast((one) => one.name.startsWith(`#${partId} `))?.id ?? "";

			await t.runs.reported({ agent: issueAgent, event: "done" });
			const buildAgent = t.spawns.findLast((one) => one.name.startsWith(`#${partId} `))?.id ?? "";

			await t.runs.reported({ agent: buildAgent, event: "done" });
			const reviewAgent = t.spawns.findLast((one) => one.name === `#${partId} Reviewer`)?.id ?? "";

			await t.runs.reported({ agent: reviewAgent, event: "approve" });
			await t.runs.pr(partId, frame({ state: "merged", approved: true }));
		}

		const whole = t.todos.get(1);

		if (whole !== undefined) whole.blocked = false;

		await t.runs.unblocked(1);

		expect(t.spawns.at(-1)?.name).toBe("#1 Reviewer");
		await t.runs.reported({ agent: t.lastAgent(), event: "approve" });
		expect(t.calls).toContain("arm 7");
	});
});
