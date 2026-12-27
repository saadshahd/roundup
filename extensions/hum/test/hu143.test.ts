import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { createRuns, type Host, type Library, type StepSpawn } from "../src/run.ts";
import type { Saved } from "../src/saved.ts";
import { Kind } from "../src/schema.ts";
import { report } from "./report.ts";

const read = (file: string) => readFileSync(new URL(`../${file}`, import.meta.url), "utf8");

const library: Library = { kinds: { fix: Kind.parse(JSON.parse(read("defaults/kinds/fix.json"))) }, roles: {} };

const world = (todosAtOnce = 3) => {
	const kept = new Map<number, Saved>();
	const owner = new Map<number, string>();
	const thread = new Map<number, { author: string; body: string }[]>();
	const spawns: StepSpawn[] = [];
	const asks: { id: number; text: string; choices: readonly string[] }[] = [];
	const sent: { agent: string; body: string }[] = [];
	let handed = 0;

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body: "Kind: fix", refs: [] }),
		pad: async () => "",
		comments: async (id) => thread.get(id) ?? [],
		settings: async () => ({ todosAtOnce, runCap: 8 }),
		spawn: async (params) => {
			spawns.push(params);

			return { id: `agent-${spawns.length}` };
		},
		ask: async (params) => {
			asks.push(params);
			owner.set(params.id, "you");
			thread.set(params.id, [...(thread.get(params.id) ?? []), { author: "ext:hum", body: params.text }]);
		},
		send: async (agent, body) => void sent.push({ agent, body }),
		has: async () => true,
		complete: async () => undefined,
		handToUser: async (id) => void (handed += 1, owner.set(id, "you")),
		takeBack: async (id) => void owner.set(id, "ext:hum"),
		openPr: async () => ({ number: 0 }),
		armAutoMerge: async () => {},
		owned: async () => [...owner].flatMap(([id, who]) => (who === "ext:hum" ? [id] : [])),
		asking: async () => [...owner].flatMap(([id, who]) => (who === "you" && kept.get(id)?.ask !== undefined && kept.get(id)?.stopped !== true ? [id] : [])),
		stopped: async () => [...owner].flatMap(([id, who]) => (who === "you" && kept.get(id)?.stopped === true ? [id] : [])),
		load: async (id) => kept.get(id),
		save: async (id, record) => void (record === undefined ? kept.delete(id) : kept.set(id, JSON.parse(JSON.stringify(record)))),
	};

	const reply = (id: number, body: string) => void thread.set(id, [...(thread.get(id) ?? []), { author: "you", body }]);

	return { host, kept, owner, thread, spawns, asks, sent, reply, handed: () => handed, restart: () => createRuns(host, library) };
};

const asking = async (w: ReturnType<typeof world>, id = 7) => {
	const runs = w.restart();

	w.owner.set(id, "ext:hum");
	await runs.owned(id);
	await report(runs, `agent-${w.spawns.length}`);
	await report(runs, `agent-${w.spawns.length}`);

	return runs;
};

describe("HU143", () => {
	it("hu143_an_open_question_survives_a_restart_of_hum", async () => {
		const w = world();

		await asking(w);

		const again = w.restart();

		await again.restore();

		expect(w.asks).toHaveLength(1);

		await again.answered(7, { choice: "Go on" });

		expect(w.sent).toEqual([{ agent: "agent-2", body: "Go on" }]);
		expect(w.spawns).toHaveLength(3);
	});

	it("hu143_an_open_question_survives_a_restart_of_the_daemon", async () => {
		const w = world(1);

		await asking(w);

		const again = w.restart();

		await again.restore();
		await again.restore();

		expect(w.asks).toHaveLength(1);

		await again.answered(7, { choice: "Go on" });

		expect(w.sent).toEqual([{ agent: "agent-2", body: "Go on" }]);
	});

	it("hu143_an_answer_given_while_hum_was_down_applies", async () => {
		const w = world();

		await asking(w);
		w.reply(7, "Go on");
		w.owner.set(7, "ext:hum");
		await w.restart().restore();

		expect(w.sent).toEqual([{ agent: "agent-2", body: "Go on" }]);
		expect(w.asks).toHaveLength(1);
	});

	it("hu143_an_answer_found_in_the_thread_applies", async () => {
		const w = world();

		await asking(w);
		w.thread.set(7, [{ author: "you", body: "Go on" }, ...(w.thread.get(7) ?? [])]);
		w.owner.set(7, "ext:hum");
		await w.restart().restore();

		expect(w.sent).toEqual([]);

		w.reply(7, "Go on");
		await w.restart().restore();

		expect(w.sent).toEqual([{ agent: "agent-2", body: "Go on" }]);
	});

	it("hu143_an_answer_applies_once", async () => {
		const w = world();

		await asking(w);
		w.reply(7, "Go on");
		w.owner.set(7, "ext:hum");
		await w.restart().restore();
		await w.restart().restore();

		expect(w.sent).toHaveLength(1);
	});

	it("hu143_a_stopped_todo_is_not_taken_back", async () => {
		const w = world();
		const runs = await asking(w);

		await runs.halted(7);

		const spawned = w.spawns.length;

		await w.restart().restore();

		expect(w.spawns).toHaveLength(spawned);
		expect(w.sent).toEqual([]);
	});
});

describe("HU144", () => {
	const crowded = async () => {
		const w = world(1);
		const runs = await asking(w);

		w.owner.set(8, "ext:hum");
		await runs.owned(8);

		return { w, runs };
	};

	it("hu144_an_answer_with_no_free_place_is_saved", async () => {
		const { w, runs } = await crowded();

		await runs.answered(7, { choice: "Go on" });

		expect(w.kept.get(7)?.run?.pending).toEqual({ event: "go-on" });
		expect(w.spawns).toHaveLength(3);
	});

	it("hu144_a_queued_answer_goes_on_after_a_restart", async () => {
		const { w, runs } = await crowded();

		await runs.answered(7, { choice: "Go on" });
		w.owner.set(7, "ext:hum");

		const again = w.restart();

		await again.restore();

		expect(w.spawns).toHaveLength(3);

		await report(again, "agent-3");
		await report(again, "agent-4");

		expect(w.spawns.map((s) => s.todo)).toEqual([7, 7, 8, 8, 7]);
		expect(w.kept.get(7)?.run?.pending).toBeUndefined();
	});

	it("hu144_a_report_with_no_free_place_is_saved", async () => {
		const w = world(1);
		const runs = w.restart();

		w.owner.set(7, "ext:hum");
		await runs.owned(7);
		await runs.idle("agent-1");
		w.owner.set(8, "ext:hum");
		await runs.owned(8);
		await report(runs, "agent-1");

		expect(w.kept.get(7)?.run?.pending).toEqual({ event: "done" });
		expect(w.spawns.map((s) => s.todo)).toEqual([7, 8]);

		const again = w.restart();

		await again.restore();
		await report(again, "agent-2");
		await report(again, "agent-3");

		expect(w.spawns.map((s) => s.todo)).toEqual([7, 8, 8, 7]);
	});
});
