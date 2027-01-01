import { describe, expect, it } from "vitest";
import type { Choose } from "../../../packages/contracts/generated/choose/Choose";
import type { ChooseParams } from "../../../packages/contracts/generated/choose/ChooseParams";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { kindOf } from "../src/type.ts";
import type { Saved } from "../src/saved.ts";
import { setup, type Setup, textsOf } from "./pr.ts";
import { change, findOut } from "./type-fixtures.ts";

const kinds = { Change: kindOf(change), "Find out": kindOf(findOut) };

const versions = { "Change@1": kinds.Change, "Find out@1": kinds["Find out"] };

const model = (choice: string | null, reason = "It reads like a change.") => {
	const calls: ChooseParams[] = [];

	return {
		calls,
		choose: async (params: ChooseParams): Promise<Choose> => {
			calls.push(params);

			return { status: "answered", answers: [{ choice, reason }], calls: 1 };
		},
	};
};

const picking = (over: Setup & { readonly said?: ReturnType<typeof model> } = {}) => {
	const { said, ...rest } = over;
	const host = said === undefined ? rest.host : { ...rest.host, choose: said.choose };

	return setup({ kinds, versions, body: "", ...rest, host });
};

const pickOf = (panel: Panel | undefined) => Object.values(panel?.elements ?? {}).find((element) => element.kind === "segments" || element.kind === "select");

describe("HU211", () => {
	it("hu211_a_named_type_wins_without_a_model", async () => {
		const said = model("Change");
		const t = picking({ title: "find out: why the build is slow", said });

		await t.runs.owned(1);

		expect(said.calls).toEqual([]);
		expect(textsOf(t.panel())).toContain("You said “find out”, so Hum did not choose.");
		expect(t.spawns).toHaveLength(1);
	});

	it("hu211_a_word_that_is_a_type_name_names_no_type", async () => {
		const said = model("Change");
		const t = picking({ title: "change the colour of the badge", said });

		await t.runs.owned(1);

		expect(said.calls).toHaveLength(1);
	});

	it("hu211_a_kind_line_names_a_type_with_spaces", async () => {
		const said = model("Change");
		const t = picking({ title: "slow build", body: "Kind: Find out", said });

		await t.runs.owned(1);

		expect(said.calls).toEqual([]);
		expect(textsOf(t.panel())).toContain("You said “find out”, so Hum did not choose.");
	});

	it("hu211_the_model_picks_with_a_reason", async () => {
		const said = model("Change", "It adds a button.");
		const t = picking({ title: "add a button", said });

		await t.runs.owned(1);

		expect(said.calls[0]?.choices).toEqual(["Change", "Find out"]);
		expect(said.calls[0]?.question).toContain("Find out: done when you have read the answer");
		expect(textsOf(t.panel())).toContain("It adds a button.");
		expect(t.spawns).toHaveLength(1);
	});

	it("hu211_could_not_tell_asks_the_user_first", async () => {
		const t = picking({ title: "the thing", said: model(null, "It could be either.") });

		await t.runs.owned(1);

		expect(t.asks).toMatchObject([{ text: "It could be either.", choices: ["Change", "Find out"] }]);
		expect(t.spawns).toEqual([]);

		const segments = pickOf(t.panel());

		expect(segments).toMatchObject({ kind: "segments", value: "", off: false });
		expect(Object.values(t.panel()?.elements ?? {}).filter((one) => one.kind === "button" && (one.label === "Change" || one.label === "Find out"))).toEqual([]);

		await t.runs.answered(1, { choice: "Find out" });

		expect(t.spawns).toHaveLength(1);
		expect(textsOf(t.panel())).toContain("You chose it.");
	});

	it("hu234_could_not_tell_shows_the_models_reason", async () => {
		const t = picking({ title: "the thing", said: model(null, "It could be either.") });

		await t.runs.owned(1);

		expect(textsOf(t.panel())).toContain("It could be either.");
		expect(textsOf(t.panel())).not.toContain("Hum could not tell. Which is it?");
	});

	it("hu234_no_reason_shows_could_not_tell", async () => {
		const t = picking({ title: "the thing", host: { choose: async (): Promise<Choose> => ({ status: "answered", answers: [{ choice: null }], calls: 1 }) } });

		await t.runs.owned(1);

		expect(t.asks[0]?.text).toBe("Hum could not tell. Which is it?");
		expect(textsOf(t.panel())).toContain("Hum could not tell. Which is it?");
	});

	it("hu211_a_failed_model_says_hum_could_not_tell", async () => {
		const t = picking({ title: "the thing", host: { choose: async () => Promise.reject(new Error("down")) } });

		await t.runs.owned(1);

		expect(t.asks[0]?.text).toBe("Hum could not tell. Which is it?");
	});

	it("hu211_segments_select_or_text", async () => {
		const many = Object.fromEntries(["A", "B", "C", "D", "E"].map((name) => [name, kindOf({ ...change, name })]));
		const t = picking({ title: "the thing", kinds: many, versions: Object.fromEntries(Object.entries(many).map(([name, kind]) => [`${name}@1`, kind])), said: model(null) });

		await t.runs.owned(1);

		expect(pickOf(t.panel())?.kind).toBe("select");
	});

	it("hu211_segments_select_or_text", async () => {
		const named = (names: string[]) => {
			const made = Object.fromEntries(names.map((name) => [name, kindOf({ ...change, name })]));

			return { kinds: made, versions: Object.fromEntries(Object.entries(made).map(([name, kind]) => [`${name}@1`, kind])) };
		};

		for (const [names, shown] of [[["A", "B", "C", "D"], "segments"], [["A", "B"], "segments"], [["A", "B", "C", "D", "E"], "select"]] as const) {
			const t = picking({ title: "the thing", ...named([...names]), said: model(null) });

			await t.runs.owned(1);

			expect(pickOf(t.panel())?.kind).toBe(shown);
		}

		const one = picking({ title: "the thing", ...named(["A"]), said: model(null) });

		await one.runs.owned(1);

		expect(pickOf(one.panel())).toBeUndefined();
		expect(textsOf(one.panel())).toContain("A");
	});

	it("hu211_a_part_has_its_parents_type", async () => {
		const said = model("Find out");
		const run: NonNullable<Saved["run"]> = { kind: "Change", state: "building", talks: true, log: ["run"], fixRuns: [], parts: [{ id: 2, title: "part", body: "", blockers: [] }] };
		const t = picking({ said, owned: [1], host: { todo: async (id) => ({ id, title: id === 1 ? "Big work" : "A piece", body: "", refs: [] }) }, saved: { 1: { run, ask: { text: "Waiting", choices: [], cap: undefined } } } });

		await t.runs.restore();
		await t.runs.owned(2);

		expect(said.calls).toEqual([]);
		expect(textsOf(t.panel())).toContain("Part of Big work");
		expect(t.spawns).toHaveLength(1);
	});

	it("hu211_could_not_tell_waits_first_in_the_list", async () => {
		const answers = [model("Change"), model(null)];
		const t = picking({ title: "the thing", todosAtOnce: 2, host: { choose: async (params) => answers.shift()?.choose(params) ?? Promise.reject(new Error("none")) } });

		await t.runs.owned(1);
		await t.runs.owned(2);

		const keys = Object.keys(t.panel()?.elements ?? {});

		expect(t.asks).toHaveLength(1);
		expect(t.asks[0]).toMatchObject({ id: 2 });
		expect(keys.findIndex((key) => key.startsWith("wait-2-"))).toBeGreaterThanOrEqual(0);
		expect(keys.findIndex((key) => key.startsWith("wait-2-"))).toBeLessThan(keys.findIndex((key) => key.startsWith("wait-1-")));
	});

	it("hu211_no_agent_starts", async () => {
		const t = picking({ title: "the thing", said: model("Change") });

		await t.runs.owned(1);

		expect(t.spawns).toHaveLength(1);
		expect(t.spawns.every((prompt) => !prompt.includes("Pick the kind of work"))).toBe(true);
	});

	it("hu211_the_pick_is_not_written_to_the_todo", async () => {
		const comments: string[] = [];
		const t = picking({ title: "the thing", body: "text", said: model("Change"), host: { comment: async (_id: number, body: string) => void comments.push(body) } });

		await t.runs.owned(1);

		expect(comments).toEqual([]);
		expect(t.store.get(1)?.run?.pick).toMatchObject({ by: "hum" });
		expect(t.spawns[0]).toContain("text");
	});
});
