import { readdirSync, readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { kindMachine, nextStep } from "../src/machine.ts";
import { Kind } from "../src/schema.ts";
import { checkType, kindOf, type Type } from "../src/type.ts";
import { change, draftFirst, findOut, step } from "./type-fixtures.ts";

const without = (type: Type, id: string): Type => ({ ...type, steps: type.steps.filter((one) => one.id !== id) });

const swap = (type: Type, a: string, b: string): Type => {
	const steps = type.steps.slice();
	const [x, y] = [steps.findIndex((one) => one.id === a), steps.findIndex((one) => one.id === b)];

	const first = steps[x];
	const second = steps[y];

	if (first === undefined || second === undefined) throw new Error("a swapped step is not in the type");

	steps[x] = second;
	steps[y] = first;

	return { ...type, steps };
};

const replace = (type: Type, id: string, extra: Partial<Type["steps"][number]>): Type => ({ ...type, steps: type.steps.map((one) => (one.id === id ? { ...one, ...extra } : one)) });

describe("hu203_each_refusal_names_its_step_and_line", () => {
	const draft = draftFirst;

	const rows: [string, Type, string, string][] = [
		["no name", replace(change, "issue", { name: "" }), "issue", "Name the new step first."],
		["review missing", without(change, "review"), "merge", "This type could merge a PR nobody reviewed. Put Review before Merge."],
		["review after merge", swap(change, "review", "merge"), "review", "This type could merge a PR nobody reviewed. Put Review before Merge."],
		["checks missing", without(change, "checks"), "merge", "This type could merge a PR whose checks never ran. Put Checks before Merge."],
		["review optional", replace(change, "review", { optional: "" }), "review", "This type could merge a PR nobody reviewed. Review cannot be optional."],
		["no build", without(change, "build"), "merge", "Nothing builds the change, so there is no PR to merge."],
		["checks before build", swap(change, "checks", "build"), "checks", "Checks comes before the build, so there is no PR yet."],
		["pick missing", without(draft, "pick"), "draft", "Hum could build a draft you never approved. Put Pick before the build."],
		["pick after build", swap(draft, "pick", "build"), "pick", "Hum could build a draft you never approved. Put Pick before the build."],
		["pick without draft", without({ ...draft, steps: draft.steps.filter((one) => one.id !== "draft") }, "x"), "pick", "There is no draft to pick from yet. Put the draft before Pick."],
		["nothing looks", without(findOut, "look"), "read", "Nothing looks into it, so there is no answer to read."],
		["step after the end", { ...change, steps: [...change.steps, step("extra", "Tidy", "Agent")] }, "extra", "Nothing reaches “Tidy”: the Todo ends at Merge."],
		["fails to a removed step", replace(change, "checks", { fails: "gone" }), "checks", "When “Checks” fails, it goes to a step you removed."],
		["fails to a later step", replace(change, "checks", { fails: "review" }), "checks", "When “Checks” fails, it goes to a step that comes later."],
		["agent without prompt", replace(change, "issue", { prompt: "" }), "issue", "“Issue” has no prompt, so its Agent has nothing to do."],
	];

	it.each(rows)("%s", (_, type, at, line) => expect(checkType(type)).toEqual({ step: at, line }));
});

describe("hu203_the_first_that_fits_wins", () => {
	it("names a missing name before a missing review", () => {
		expect(checkType(replace(without(change, "review"), "issue", { name: "" }))?.line).toBe("Name the new step first.");
	});

	it("names the review before the checks", () => {
		expect(checkType(without(without(change, "review"), "checks"))?.line).toContain("Put Review before Merge.");
	});
});

describe("hu203_a_type_holds_these_fields", () => {
	it.each([change, draftFirst, findOut])("passes $name", (type) => expect(checkType(type)).toBeUndefined());
});

describe("hu203_a_pure_function_makes_a_kind", () => {
	it("turns the same type into equal kinds", () => expect(kindOf(draftFirst)).toEqual(kindOf(structuredClone(draftFirst))));

	it("runs Draft first from the draft to the end, treating Ask as the Todo itself", () => {
		const kind = kindOf(draftFirst);
		const order: string[] = [kind.machine.initial];

		for (let state = kind.machine.initial; state !== "done" && order.length < 20; ) {
			const next = nextStep(kind, state, state === "pick" ? "go-on" : state === "review" ? "approve" : state === "merge" ? "merged" : "done");

			state = next ?? "done";
			order.push(state);
		}

		expect(order).toEqual(["draft", "pick", "issue", "build", "checks", "review", "merge", "done"]);
		expect(kind.machine.states.done?.end).toBe("merged");
	});

	it("ends Find out at an answer and skips the optional Pad only when skipped", () => {
		const kind = kindOf(findOut);

		expect(nextStep(kind, "look", "done")).toBe("pad");
		expect(nextStep(kind, "look", "done", { touched: () => [], talks: false, skipped: ["pad"] })).toBe("read");
		expect(kind.machine.states.done?.end).toBe("answer");
		expect(() => kindMachine(kind)).not.toThrow();
	});

	it("sends a failure back to the step in fails", () => {
		expect(nextStep(kindOf(change), "checks", "error")).toBe("build");
	});
});

describe("hu203_past_a_limit_the_user_is_asked", () => {
	it("comes to the user after 3 fixes of the step sent back to", () => {
		const kind = kindOf(change);
		const reads = (count: number) => ({ touched: () => [], talks: false, visits: { build: count } });

		expect(nextStep(kind, "checks", "error", reads(2))).toBe("build");
		expect(nextStep(kind, "checks", "error", reads(3))).toBe("limit");
		expect(kind.machine.states.limit?.meta?.interaction?.textEvent).toBe("answered");
	});
});

describe("hu203_build_splits_and_each_part_takes_the_steps_from_build", () => {
	it("files the parts, waits for them, then goes on to the step after Build", () => {
		const kind = kindOf(change);

		expect(nextStep(kind, "build", "needs-split")).toBe("splitting");
		expect(nextStep(kind, "splitting", "done")).toBe("parting");
		expect(nextStep(kind, "parting", "done")).toBe("checks");
	});
});

describe("hu203_existing_kind_files_load_and_run_the_same", () => {
	const dir = new URL("../defaults/kinds/", import.meta.url);

	it.each(readdirSync(dir))("%s parses to its own value", (file) => {
		const raw = JSON.parse(readFileSync(new URL(file, dir), "utf8"));

		const kind = Kind.parse(raw);

		expect(Kind.parse(kind)).toEqual(kind);
		expect(Object.values(kind.machine.states).every((node) => node.end === undefined)).toBe(true);
		expect(() => kindMachine(Kind.parse(raw))).not.toThrow();
	});
});
