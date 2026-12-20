import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { kindMachine, nextStep } from "../src/machine.ts";
import { HumConfig, Kind } from "../src/schema.ts";

const read = (file: string) => JSON.parse(readFileSync(new URL(`../${file}`, import.meta.url), "utf8"));

/** [state, result, the step the kind names next] */
const STEPS = {
	check: [
		["building", "done", "checking"],
		["building", "error", "stuck"],
		["building", "run-cap", "asking"],
		["checking", "done", "reviewing"],
		["checking", "error", "fixing"],
		["fixing", "done", "checking"],
		["fixing", "error", "stuck"],
		["fixing", "run-cap", "asking"],
		["reviewing", "error", "stuck"],
		["reviewing", "approve", "merging"],
		["reviewing", "request-changes", "fixing"],
		["reviewing", "needs-owner", "owner-review"],
		["owner-review", "owner-approved", "merging"],
		["owner-review", "owner-rejected", "fixing"],
		["merging", "merged", "done"],
		["asking", "answered", "building"],
	],
	docs: [
		["building", "done", "checking"],
		["building", "error", "stuck"],
		["building", "run-cap", "asking"],
		["checking", "done", "merging"],
		["checking", "error", "fixing"],
		["fixing", "done", "checking"],
		["fixing", "error", "stuck"],
		["fixing", "run-cap", "asking"],
		["merging", "merged", "done"],
		["asking", "answered", "building"],
	],
	feature: [
		["ideating", "agreed", "shaping"],
		["ideating", "error", "stuck"],
		["shaping", "agreed", "planning-after-talk"],
		["shaping", "error", "stuck"],
		["planning", "error", "stuck"],
		["planning", "plan-ready", "building"],
		["planning", "needs-split", "splitting"],
		["splitting", "done", "done"],
		["planning", "plan-blocked", "asking"],
		["planning-after-talk", "error", "stuck"],
		["planning-after-talk", "plan-ready", "building"],
		["planning-after-talk", "needs-split", "splitting"],
		["planning-after-talk", "plan-blocked", "asking"],
		["building", "done", "checking"],
		["building", "error", "stuck"],
		["building", "run-cap", "asking"],
		["checking", "done", "reviewing"],
		["checking", "error", "fixing"],
		["fixing", "done", "checking"],
		["fixing", "error", "stuck"],
		["fixing", "run-cap", "asking"],
		["reviewing", "error", "stuck"],
		["reviewing", "approve", "merging"],
		["reviewing", "request-changes", "fixing"],
		["reviewing", "needs-owner", "owner-review"],
		["owner-review", "owner-approved", "merging"],
		["owner-review", "owner-rejected", "fixing"],
		["merging", "merged", "done"],
		["asking", "answered", "building"],
	],
	hotfix: [
		["building", "done", "checking"],
		["building", "error", "stuck"],
		["building", "run-cap", "asking"],
		["checking", "done", "owner-review"],
		["checking", "error", "fixing"],
		["fixing", "done", "checking"],
		["fixing", "error", "stuck"],
		["fixing", "run-cap", "asking"],
		["owner-review", "owner-approved", "merging"],
		["owner-review", "owner-rejected", "fixing"],
		["merging", "merged", "done"],
		["asking", "answered", "building"],
	],
} satisfies Record<string, readonly (readonly [string, string, string])[]>;

describe("HU22b", () => {
	it("hu22b_the_next_step_is_the_one_the_kind_names", () => {
		const listed = HumConfig.parse(read("defaults/hum.json")).kinds;

		for (const [name, steps] of Object.entries(STEPS)) {
			const kind = Kind.parse(read(`defaults/kinds/${name}.json`));

			expect(listed).toContain(name);
			expect(() => kindMachine(kind)).not.toThrow();
			expect(steps.map(([state, result]) => nextStep(kind, state, result))).toEqual(steps.map(([, , next]) => next));
			expect(nextStep(kind, "merging", "approve")).toBeUndefined();
		}
	});
});
