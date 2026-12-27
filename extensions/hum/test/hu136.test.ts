import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { panelOf, type Row } from "../src/panel.ts";
import { readChange } from "../src/change.ts";
import { createRuns, type Host, type Library } from "../src/run.ts";
import { Kind } from "../src/schema.ts";
import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { buttonsOf, fixture, waitFixture } from "./panel.ts";

const agents = { 0: "agent-0", 1: "agent-1", 2: "agent-2", 3: "agent-3", 4: "agent-4" };

const detail = (row: Row) => {
	const panel = panelOf([row]);
	const wait = panel.elements[`wait-${row.todo}`];

	return { panel, parts: wait?.kind === "wait-row" ? wait.children : [] };
};

const kinds = (row: Row) => {
	const { panel, parts } = detail(row);

	return parts.map((id) => id.replace(`wait-${row.todo}-`, "").replace(/-\d+$/, "") + ":" + (panel.elements[id]?.kind ?? "?"));
};

const acts = (row: Row) => buttonsOf(panelOf([row]), `wait-${row.todo}`).map((button) => [button.label, button.icon ?? null, button.primary] as const);

const review = (over: Partial<Row> = {}) => fixture(1, { turn: "you", rung: 4, review: true, wait: waitFixture(1, { choices: ["Approve", "Stop"] }), agents, files: [{ path: "a.md", added: 41, removed: 6 }], ...over });

describe("HU136", () => {
	it("hu136_detail_part_order", () => {
		expect(kinds(review())).toEqual(["title:heading", "track:step-track", "file:sentence", "actions:action-bar"]);
		expect(kinds(fixture(2, { turn: "stuck", rung: 3, cause: "Conflict with main in `a.md`", wait: waitFixture(2, { choices: ["Restart", "Stop"] }), agents }))).toEqual(["title:heading", "track:step-track", "cause:sentence", "actions:action-bar"]);
		expect(kinds(fixture(3, { place: "queued", turn: undefined, rung: 0, chip: "next", after: "Starts after #1" }))).toEqual(["title:heading", "after:text", "actions:action-bar"]);
	});

	it("hu136_queued_row_shape", () => {
		const { panel } = detail(fixture(3, { place: "queued", turn: undefined, rung: 0, chip: "2nd in line", after: "Starts after #1" }));
		const row = panel.elements["wait-3"];
		const chip = row?.kind === "wait-row" && row.chip != null ? panel.elements[row.chip] : undefined;
		const track = row?.kind === "wait-row" && row.track != null ? panel.elements[row.track] : undefined;

		expect(chip).toMatchObject({ kind: "chip", text: "2nd in line" });
		expect(track?.kind).toBe("step-track");
		expect(row?.kind === "wait-row" ? row.children : []).not.toContain("wait-3-line");
	});

	it("hu136_blocked_todo_is_not_listed", () => {
		const panel = panelOf([fixture(1, { place: "waiting", turn: undefined, rung: 0, chip: "waits on #8" }), fixture(2, { turn: "agent", rung: 2 })]);
		const root = panel.elements.root;

		expect(root?.kind === "stack" ? root.children.filter((id) => id.startsWith("wait-")) : []).toEqual(["wait-2"]);
	});

	it("hu136_files_carry_counts", () => {
		const { panel } = detail(review({ files: [{ path: "a.md", added: 41, removed: 6 }, { path: "b.md", added: 0, removed: 2 }] }));
		const first = panel.elements["wait-1-file-0"];

		expect(first).toEqual({ kind: "sentence", parts: [{ text: "+41", tone: "green", mono: true }, { text: " −6 ", tone: "red", mono: true }, { text: "a.md", mono: true }] });
		expect(panel.elements["wait-1-file-1"]?.kind).toBe("sentence");
	});

	it("hu136_files_are_read_from_numstat", () => {
		const cwd = mkdtempSync(join(tmpdir(), "hu136-"));
		const git = (...args: string[]) => execFileSync("git", args, { cwd, encoding: "utf8" });

		git("init", "-q", "-b", "main");
		git("config", "user.email", "a@b.c");
		git("config", "user.name", "a");
		writeFileSync(join(cwd, "a.md"), "1\n2\n3\n");
		git("add", ".");
		git("commit", "-qm", "base");
		git("update-ref", "refs/remotes/origin/main", "HEAD");
		git("symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/main");
		writeFileSync(join(cwd, "a.md"), "1\n4\n5\n6\n");
		git("commit", "-qam", "change");

		const change = readChange(cwd, { loosenedCheck: { added: [], removed: [] }, enginePackage: "x", lockfiles: [] }, "origin/main");

		expect(change.files).toEqual([{ path: "a.md", added: 3, removed: 2 }]);
	});

	it("hu136_default_act_only_where_a_button", () => {
		const rows = [
			fixture(1, { turn: "agent", rung: 1, agents, step: "Plan" }),
			fixture(2, { turn: "hum", rung: 3, agents }),
			fixture(3, { turn: "hum", rung: 5, agents }),
			fixture(4, { place: "landed", turn: undefined, rung: 6, agents }),
			fixture(5, { place: "stopped", turn: undefined, rung: -1 }),
		];

		for (const row of rows) expect(acts(row).filter(([, , primary]) => primary)).toEqual([]);

		expect(acts(review()).filter(([, , primary]) => primary).map(([label]) => label)).toEqual(["Approve and land"]);
		expect(acts(fixture(6, { turn: "you", rung: 0, agents: { 0: "agent-0" }, step: "Talk" })).filter(([, , primary]) => primary).map(([label]) => label)).toEqual(["Answer the Agent"]);
	});

	it("hu136_actions_talk_agent_planning_building_fixing", () => {
		expect(acts(fixture(1, { turn: "agent", rung: 0, agents, step: "Talk" }))).toEqual([["Talk Agent", "square-terminal", false], ["Stop", "circle-stop", false]]);
		expect(acts(fixture(1, { turn: "agent", rung: 3, agents, step: "Fix", fixing: "1/3" })).map(([label]) => label)).toEqual(["Fix Agent", "Stop"]);
	});

	it("hu136_actions_hum_checks", () => {
		expect(acts(fixture(1, { turn: "hum", rung: 3, agents }))).toEqual([["Check output", "scroll-text", false], ["Stop", "circle-stop", false]]);
	});

	it("hu136_actions_landing", () => {
		expect(acts(fixture(1, { turn: "hum", rung: 5, agents }))).toEqual([]);
	});

	it("hu136_actions_your_review", () => {
		expect(acts(review())).toEqual([["Diff", "diff", false], ["Ask for changes", "message-circle", false], ["Approve and land", null, true]]);
	});

	it("hu136_actions_stuck", () => {
		expect(acts(fixture(1, { turn: "stuck", rung: 3, cause: "x", wait: waitFixture(1, { choices: ["Restart", "Stop"] }), agents, step: "Check" }))).toEqual([["Check Agent", "square-terminal", false], ["Rebuild on main", null, true], ["Stop", "circle-stop", false]]);
	});

	it("hu136_actions_landed", () => {
		expect(acts(fixture(1, { place: "landed", turn: undefined, rung: 6, agents }))).toEqual([["Clear", "x", false]]);
	});

	it("hu136_icons", () => {
		const queued = acts(fixture(1, { place: "queued", turn: undefined, rung: 0, chip: "next", after: "Starts after #2" }));

		expect(queued).toEqual([["Take it out of hum's line", "circle-stop", false], ["Start next", null, true]]);
		expect(acts(fixture(2, { place: "stopped", turn: undefined, rung: -1, chip: "stopped" }))).toEqual([["Give it back to hum", "undo-2", false]]);
	});

	it("hu136_landed_ladder", () => {
		const { panel } = detail(fixture(1, { place: "landed", turn: undefined, rung: 6, agents }));

		expect(panel.elements["wait-1-track"]).toMatchObject({ tone: "green", label: "" });
	});

	it("hu136_fixing_step_words", () => {
		const { panel } = detail(fixture(1, { turn: "agent", rung: 3, agents, step: "Fix", fixing: "1/3" }));
		const track = panel.elements["wait-1-track"];

		expect(track?.kind === "step-track" ? [track.steps[track.at], track.label] : []).toEqual(["Check 1/3", "Agent"]);
	});

	it("hu136_a_stopped_row_comes_last", () => {
		const panel: Panel = panelOf([fixture(1, { place: "stopped", turn: undefined, rung: -1, chip: "stopped" }), fixture(2, { place: "landed", turn: undefined, rung: 6 })]);
		const root = panel.elements.root;
		const kept = panel.elements["wait-1-kept"];

		expect(root?.kind === "stack" ? root.children.slice(2) : []).toEqual(["wait-2", "wait-1"]);
		expect(kept).toEqual({ kind: "text", text: "Its branch keeps the work" });
		expect(panel.elements["wait-1"]).toMatchObject({ kind: "wait-row", tone: "quiet" });
	});
});

const kind = Kind.parse(JSON.parse(readFileSync(new URL("../defaults/kinds/fix.json", import.meta.url), "utf8")));

const short = Kind.parse({ ...kind, machine: { id: "short", version: "1", initial: "working", states: { working: { invoke: { src: "work", onDone: { target: "done" }, onError: { target: "stuck" } } }, stuck: { tags: ["stuck"] }, done: { type: "final" } } } });

const library: Library = { kinds: { fix: short }, roles: {} };

const live = () => {
	const shown: Panel[] = [];
	const handed: number[] = [];
	const owned: number[] = [];
	const kept = new Map<number, unknown>();
	let holds: readonly number[] = [];

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body: "Kind: fix", refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 1, runCap: 8 }),
		spawn: async () => ({ id: "agent-1" }),
		ask: async () => undefined,
		send: async () => undefined,
		has: async () => false,
		complete: async () => undefined,
		handToUser: async (id) => void handed.push(id),
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => undefined,
		show: async (panel) => void shown.push(panel),
		save: async (id, record) => void kept.set(id, record),
		stopped: async () => holds,
		parts: { create: async () => 0, own: async (id) => void owned.push(id) },
	};

	return { runs: createRuns(host, library), shown, handed, owned, kept, holds: (ids: readonly number[]) => void (holds = ids) };
};

const rowsIn = (panel: Panel | undefined) => Object.keys(panel?.elements ?? {}).filter((id) => /^wait-\d+$/.test(id));

describe("HU136 stop", () => {
	it("hu136_stop_keeps_a_stopped_row", async () => {
		const { runs, shown, handed, kept, holds } = live();

		await runs.owned(5);
		holds([5]);
		await runs.halted(5);

		expect(handed).toEqual([5]);
		expect(kept.get(5)).toEqual({ stopped: true });
		expect(shown.at(-1)?.elements["wait-5-chip"]).toMatchObject({ text: "stopped" });
	});

	it("hu136_give_it_back_queues_again", async () => {
		const { runs, owned, kept, holds } = live();

		await runs.owned(5);
		holds([5]);
		await runs.halted(5);
		holds([]);
		await runs.returned(5);

		expect(owned).toEqual([5]);
		expect(kept.get(5)).toBeUndefined();
	});

	it("hu136_a_stopped_row_leaves_with_its_todo", async () => {
		const { runs, shown, holds } = live();

		await runs.owned(5);
		holds([5]);
		await runs.halted(5);
		expect(rowsIn(shown.at(-1))).toEqual(["wait-5"]);

		holds([]);
		await runs.cleared(5);

		expect(rowsIn(shown.at(-1))).toEqual([]);
	});
});
