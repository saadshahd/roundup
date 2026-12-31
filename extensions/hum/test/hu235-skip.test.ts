import { describe, expect, it } from "vitest";
import type { PathStep } from "../../../packages/contracts/generated/extension_board/PathStep";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { kindOf, type Type } from "../src/type.ts";
import { setup } from "./pr.ts";
import { step } from "./type-fixtures.ts";

const ask = step("ask", "Ask", "You");

const build = step("build", "Build and open a PR", "Agent");

const checks = step("checks", "Checks", "GitHub", { fails: "build" });

const review = step("review", "Review", "hum", { fails: "build" });

const merge = step("merge", "Merge", "hum");

const plainType: Type = { name: "Skipper", end: "merged", steps: [ask, build, checks, review, merge] };

const options = (type: Type) => ({ kind: "typed" as const, kinds: { typed: kindOf(type) }, body: "Kind: typed" });

const pathOf = (panel: Panel | undefined): readonly PathStep[] => {
	const raw = panel?.elements["wait-1-path"];

	return raw?.kind === "path" ? raw.steps : [];
};


describe("HU235", () => {
	it("hu235_a_skipped_step_draws_put_it_back_as_a_plain_button", async () => {
		const t = setup({ ...options(plainType), host: {
			needsApproval: async () => false,
			requiredChecks: async () => ["ci"],
			prState: async () => "open" as const,
			checkCommand: async () => "pnpm test",
			runCheck: async () => ({ ok: true, out: "ok" }),
		} });

		await t.runs.owned(1);
		await t.runs.skipAsk(1, "review");
		await t.runs.skipDo(1, "review", "tiny");

		const review = pathOf(t.panel()).find((one) => one.name === "Review");

		expect(review?.button).toEqual({ label: "Put it back", action: { name: "hum.put-back", args: { todo: 1, step: "review" } }, after: "note" });
		expect(review?.note).toBe("tiny");
		expect(pathOf(t.panel()).filter((one) => one.button?.label === "Put it back")).toHaveLength(1);
	});
});
