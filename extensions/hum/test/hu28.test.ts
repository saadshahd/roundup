import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { createRuns, type Host, type Library } from "../src/run.ts";
import { Kind } from "../src/schema.ts";

const read = (file: string) => readFileSync(new URL(`../${file}`, import.meta.url), "utf8");

const fix = JSON.parse(read("defaults/kinds/fix.json"));

fix.machine.states.objecting.meta.interaction.choices = [{ label: "Let it go on", event: { type: "answered" } }];

const library: Library = { kinds: { fix: Kind.parse(fix) }, roles: {} };

const setup = (runCap = 8) => {
	const panels: Panel[] = [];
	let n = 0;

	const host: Host = {
		todo: async (id) => ({ id, title: `Todo ${id}`, body: "Kind: fix", refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: 2, runCap }),
		spawn: async () => ({ id: `agent-${++n}` }),
		ask: async () => undefined,
		send: async () => undefined,
		show: async (panel) => void panels.push(panel),
		complete: async () => undefined,
		handToUser: async () => undefined,
		openPr: async () => ({ number: 1 }),
		armAutoMerge: async () => undefined,
		has: async () => true,
	};

	return { panels, runs: createRuns(host, library) };
};

const last = (panels: Panel[]): Panel => {
	const panel = panels.at(-1);

	if (panel === undefined) throw new Error("hum showed no panel");

	return panel;
};

const waitsOf = (panel: Panel) => {
	const root = panel.elements.root;

	return root?.kind === "stack" ? root.children.map((id) => panel.elements[id]).filter((element) => element?.kind === "wait-row") : [];
};

describe("HU28", () => {
	it("hu28_each_open_question_is_a_wait", async () => {
		const { panels, runs } = setup();

		await runs.owned(7);
		await runs.ended("agent-1", "done");
		await runs.ended("agent-2", "done");

		expect(waitsOf(last(panels))).toMatchObject([{ kind: "wait-row", icon: "message-circle-question", title: "#7 Todo 7" }]);
	});

	it("hu28_choices_are_answer_buttons", async () => {
		const { panels, runs } = setup();

		await runs.owned(7);
		await runs.ended("agent-1", "done");
		await runs.ended("agent-2", "done");
		const buttons = Object.values(last(panels).elements).filter((element) => element.kind === "button");

		expect(buttons).toContainEqual({ kind: "button", label: "Let it go on", action: { name: "answer", args: {}, answer: { todo: 7, choice: "Let it go on" } } });
	});

	it("hu28_write_a_note_opens_the_ask_bar_on_the_todo", async () => {
		const { panels, runs } = setup();

		await runs.owned(7);
		await runs.ended("agent-1", "done");
		await runs.ended("agent-2", "done");
		const note = Object.values(last(panels).elements).find((element) => element.kind === "button" && element.label === "Write a note");

		expect(note).toMatchObject({ action: { name: "ask", ask: { item: "7" } } });
	});

	it("hu28_the_run_cap_wait_offers_continue_and_stop", async () => {
		const { panels, runs } = setup(1);

		await runs.owned(7);
		await runs.ended("agent-1", "done");

		const [wait] = waitsOf(last(panels));
		const buttons = Object.values(last(panels).elements).filter((element) => element.kind === "button");

		expect(wait).toMatchObject({ icon: "message-circle-question", title: "#7 Todo 7" });
		expect(buttons.map((button) => [button.label, button.action.answer?.choice])).toEqual([["Continue", "Continue"], ["Stop", "Stop"]]);
	});

	it("hu28_an_answer_closes_the_wait", async () => {
		const { panels, runs } = setup(1);

		await runs.owned(7);
		await runs.ended("agent-1", "done");
		await runs.answered(7, { choice: "Continue" });

		expect(Object.values(last(panels).elements).some((element) => element.kind === "decision-head")).toBe(false);
	});
});
