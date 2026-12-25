import { readFileSync } from "node:fs";
import { isDeepStrictEqual } from "node:util";
import { describe, expect, it, vi } from "vitest";
import { createCommands } from "../src/commands.ts";
import { lineOf } from "../src/panel.ts";
import { createPulling } from "../src/pull.ts";
import { driven, el, jiraOf, last, panelFor, serve, writing } from "./site.ts";
import type { Send } from "../src/rest.ts";

const calling = (): Send & { calls: string[]; writes: string[] } => {
	const base = writing();
	const writes: string[] = [];

	const send: Send = async (to, init) => {
		const url = new URL(to);
		const comment = /^\/rest\/api\/2\/issue\/([^/]+)\/comment$/.exec(url.pathname);
		const view = /^\/rest\/api\/2\/issue\/([^/]+)$/.exec(url.pathname);

		if (comment !== null) {
			writes.push(`comment ${comment[1]} ${JSON.stringify(init.body)}`);

			return new Response(null, { status: 201 });
		}

		if (view !== null && init.method !== "POST") return Response.json({ key: view[1], fields: { summary: "Fix the login", status: { name: "Doing" }, description: "Users cannot sign in." } });

		return base(to, init);
	};

	return Object.assign(send, { calls: base.calls, writes });
};

describe("JR39", () => {
	it("jr39_every_command_a_prompt_names_runs_as_written", async () => {
		const { commands }: { commands: { name: string; args: { key: string }[] }[] } = JSON.parse(readFileSync(new URL("../rup-extension.json", import.meta.url), "utf8"));
		const panels = [await panelFor({}, "all"), await panelFor({}, "all", "backlog")];
		const prompts = panels.flatMap((panel) => Object.values(panel.elements)).flatMap((element) => (element.kind === "input" && element.name === "prompt" ? [element.value ?? ""] : []));
		const named = prompts.flatMap((prompt) => [...prompt.matchAll(/rup jira ([a-z]+)((?: --[a-z]+ \S+)*)/g)].map(([, name, flags]) => ({ name, args: [...(flags ?? "").matchAll(/--([a-z]+)/g)].map(([, key]) => ({ key })) })));

		expect(new Set(named.map(({ name }) => name))).toEqual(new Set(["view", "move", "pull"]));

		for (const { name, args } of named) expect(args).toEqual(commands.find((command) => command.name === name)?.args.map(({ key }) => ({ key })));
	});
});

describe("JR16", () => {
	it("jr16_the_pull_sheet_names_the_sprints_points", async () => {
		const panel = await panelFor({}, "all", "backlog");
		const prompt = el(panel, "pull-prompt", "input").value ?? "";

		expect(el(panel, "pull", "sheet").fields).toContain("pull-prompt");
		expect(el(panel, "pull-ask", "button").action.sheet).toBe("pull");
		expect(prompt).toContain("Sprint 7");
		expect(prompt).toContain("points");
		expect(prompt).toContain("B-1, B-2");
	});

	it("jr16_nothing_starts_until_send", async () => {
		const started: { name: string; prompt: string }[] = [];
		const { board } = driven(writing(), { pull: async (params) => (started.push(params), { id: "p1" }) });

		await board.select(true);

		expect(started).toEqual([]);

		await board.pull({ prompt: "my prompt" });

		expect(started).toHaveLength(1);
		expect(started[0]?.prompt).toBe("my prompt");
	});
});

const pulled = (faults = 0, broken: { create?: boolean; assign?: boolean } = {}) => {
	const log: string[] = [];
	const exec = writing();
	const held = new Set<number>();
	const asking = new Set<number>();
	const gone = new Set<number>();
	const kept = { pending: Object.fromEntries(new Map<string, string>()) };

	const pulling = createPulling({
		jira: jiraOf(exec),
		todos: {
			create: async (title, body) => {
				if (broken.create) throw new Error("create refused");

				return log.push(`create ${title} | ${body}`), gone.delete(7), held.add(7), 7;
			},
			assign: async (id) => {
				if (broken.assign) throw new Error("assign refused");

				log.push(`assign ${id}`);
			},
			retitle: async (id, title, body) => void log.push(`retitle ${id} ${title} | ${body}`),
			ask: async (id, text, choices) => {
				if (faults-- > 0) throw new Error("stopped");

				held.delete(id);
				asking.add(id);
				log.push(`ask ${id} ${text} [${choices.join("/")}]`);
			},
			finish: async (id, note) => void log.push(`finish ${id} ${note ?? ""}`.trim()),
			open: async () => [...new Set([...held, ...asking])].flatMap((id) => (gone.has(id) ? [] : [{ id, held: held.has(id) }])),
			asking: async (id) => {
				if (gone.has(id)) throw new Error("NOT_FOUND");

				return asking.has(id);
			},
		},
		pending: async () => kept.pending,
		setPending: async (next) => void (kept.pending = { ...next }),
	});

	return { pulling, log, exec, kept, gone };
};

const adds = (exec: { calls: string[] }) => exec.calls.filter((call) => call.startsWith("add"));

describe("JR41", () => {
	it("jr41_a_failed_assign_leaves_no_ownerless_todo", async () => {
		const { pulling, log } = pulled(0, { assign: true });

		expect(await pulling.ask(["B-1"])).toEqual({ deny: "failed: assign refused" });
		expect(log).toContain("create Add 1 ticket to Sprint 7? | B-1 (2 pts)");
		expect(log).toContain("finish 7");
	});

	it("jr41_a_failed_create_leaves_no_todo", async () => {
		const { pulling, log } = pulled(0, { create: true });

		expect(await pulling.ask(["B-1"])).toEqual({ deny: "failed: create refused" });
		expect(log).toEqual([]);
	});

	it("jr41_a_good_pull_is_unchanged", async () => {
		const { pulling, log } = pulled();

		expect(await pulling.ask(["B-1"])).toMatchObject({ done: true });
		expect(log.map((line) => line.split(" ")[0])).toEqual(["create", "assign", "ask"]);
	});
});

describe("JR17", () => {
	it("jr17_the_agent_asks_one_todo_question_before_adding", async () => {
		const { pulling, log } = pulled();

		expect(await pulling.ask(["B-1", "B-2"])).toMatchObject({ done: true });
		expect(log.filter((line) => line.startsWith("ask"))).toEqual(["ask 7 Add B-1 (2 pts), B-2 (no points) to Sprint 7? [Yes/No]"]);

		expect(await pulling.ask(["B-1"])).toHaveProperty("deny");
		expect(log.filter((line) => line.startsWith("create"))).toHaveLength(1);
	});

	it("jr17_a_stop_before_the_question_asks_it_on_the_same_todo", async () => {
		const { pulling, log, kept } = pulled(1);

		await expect(pulling.ask(["B-1", "B-2"])).rejects.toThrow("stopped");

		expect(await pulling.ask(["B-1"])).toMatchObject({ done: true });
		expect(log.filter((line) => !line.startsWith("create") && !line.startsWith("assign"))).toEqual(["retitle 7 Add 1 ticket to Sprint 7? | B-1 (2 pts)", "ask 7 Add B-1 (2 pts) to Sprint 7? [Yes/No]"]);
		expect(log.filter((line) => line.startsWith("create"))).toHaveLength(1);
		expect(kept.pending).toEqual({ 7: "B-1" });
	});

	it("jr17_a_deleted_todo_blocks_no_new_pull", async () => {
		const { pulling, log, gone } = pulled();

		await pulling.ask(["B-1"]);
		gone.add(7);

		expect(await pulling.ask(["B-2"])).toMatchObject({ done: true });
		expect(log.filter((line) => line.startsWith("create"))).toHaveLength(2);
	});

	it("jr17_no_ticket_joins_the_sprint_before_the_answer", async () => {
		const no = pulled();

		await no.pulling.ask(["B-1", "B-2"]);

		expect(adds(no.exec)).toEqual([]);

		await no.pulling.answered(7, "No");

		expect(adds(no.exec)).toEqual([]);

		const yes = pulled();

		await yes.pulling.ask(["B-1", "B-2"]);
		await yes.pulling.answered(7, "Yes");

		expect(adds(yes.exec)).toEqual(["add B-1,B-2"]);
		expect(yes.log.at(-1)).toBe("finish 7");
	});

	it("jr17_a_ticket_outside_the_backlog_is_refused", async () => {
		const { pulling, log } = pulled();

		expect(await pulling.ask(["A-1"])).toEqual({ deny: "A-1 is not in the backlog" });
		expect(log).toEqual([]);
	});
});

describe("JR18", () => {
	it("jr18_view_prints_the_ticket", async () => {
		expect(await createCommands(jiraOf(calling())).view("A-2")).toEqual({ done: true, say: "A-2\nStatus: Doing\nSummary: Fix the login\n\nUsers cannot sign in." });
	});

	it("jr18_move_moves_the_ticket", async () => {
		const exec = calling();

		expect(await createCommands(jiraOf(exec)).move("A-1", "Doing")).toMatchObject({ done: true });
		expect(exec.calls).toEqual(["move A-1 Doing"]);
	});

	it("jr18_comment_adds_the_comment", async () => {
		const exec = calling();

		expect(await createCommands(jiraOf(exec)).comment("A-1", "done soon")).toMatchObject({ done: true });
		expect(exec.writes).toHaveLength(1);
		expect(exec.writes[0]).toContain("done soon");
	});

	it("jr18_each_command_names_a_jira_failure", async () => {
		const unset = createCommands(jiraOf(serve(), { apiToken: "" }));
		const line = lineOf({ kind: "unset", missing: ["apiToken"] });

		for (const said of [await unset.view("A-1"), await unset.move("A-1", "Done"), await unset.comment("A-1", "x")]) expect(said).toEqual({ deny: line });

		const out = createCommands(jiraOf(async () => new Response("no", { status: 401 })));
		const signedOut = { deny: lineOf({ kind: "signed-out" }) };

		expect(await out.view("A-1")).toEqual(signedOut);
		expect(await out.move("A-1", "Done")).toEqual(signedOut);
		expect(await out.comment("A-1", "x")).toEqual(signedOut);
	});

	it("jr18_the_manifest_declares_the_commands", () => {
		const manifest: { commands: { name: string }[] } = JSON.parse(readFileSync(new URL("../rup-extension.json", import.meta.url), "utf8"));

		expect(manifest.commands.map(({ name }) => name)).toEqual(["view", "move", "comment", "pull"]);
	});
});

const reviewing = (passing: boolean, links: Record<string, string>) => {
	const exec = writing();
	const reviewed: Record<string, string> = {};
	const { board } = driven(exec, { passed: async () => passing, links: async () => links, reviewed: async () => reviewed, setReviewed: async (next) => void Object.assign(reviewed, next) });

	return { board, moves: () => exec.calls.filter((call) => call.startsWith("move")) };
};

describe("JR19", () => {
	it("jr19_passing_checks_move_the_ticket_to_review", async () => {
		const { board, moves } = reviewing(true, { "A-2": "ag1" });

		await board.select(true);

		expect(moves()).toEqual(["move A-2 Code Review"]);
	});

	it("jr19_it_moves_once", async () => {
		const { board, moves } = reviewing(true, { "A-2": "ag1" });

		await board.select(true);
		await board.select(false);
		await board.select(true);

		expect(moves()).toHaveLength(1);
	});

	it("jr19_failing_checks_leave_the_ticket", async () => {
		const { board, moves } = reviewing(false, { "A-2": "ag1" });

		await board.select(true);

		expect(moves()).toEqual([]);
	});

	it("jr19_a_done_ticket_is_left", async () => {
		const { board, moves } = reviewing(true, { "A-5": "ag1", "A-3": "ag1" });

		await board.select(true);

		expect(moves()).toEqual([]);
	});
});

describe("JR20", () => {
	it("jr20_nothing_is_raised_outside_the_mode", async () => {
		const exec = writing();
		const passed = vi.fn(async () => true);
		const { board, shown } = driven(exec, { passed, links: async () => ({ "A-2": "ag1" }) });

		await board.pull({});
		await board.tick("B-1");

		expect(passed).not.toHaveBeenCalled();
		expect(exec.calls).toEqual([]);
		expect(shown).toHaveLength(0);
	});

	it("jr20_no_ticket_becomes_a_todo", async () => {
		const manifest: { permissions: string[] } = JSON.parse(readFileSync(new URL("../rup-extension.json", import.meta.url), "utf8"));
		const { pulling, log } = pulled();

		await pulling.ask(["B-1"]);

		expect(log.filter((line) => line.startsWith("create"))).toEqual(["create Add 1 ticket to Sprint 7? | B-1 (2 pts)"]);
		expect(manifest.permissions).toContain("todos");
	});
});

describe("JR21", () => {
	it("jr21_overlays_change_no_panel_element", async () => {
		const { board, shown } = driven(writing());

		await board.select(true);
		await board.show("backlog");

		const before = last(shown);

		for (const sheet of ["start-B-1", "pull"]) expect(before.elements[sheet]?.kind).toBe("sheet");

		await board.open("A-1");

		expect(shown).toHaveLength(3);
		expect(isDeepStrictEqual(last(shown), before)).toBe(true);
	});
});
