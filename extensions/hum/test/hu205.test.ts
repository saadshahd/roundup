import { describe, expect, it } from "vitest";
import { setup } from "./pr.ts";

const built = async (t: ReturnType<typeof setup>) => {
	await t.runs.owned(1);
	await t.runs.reported({ agent: "agent-1", event: "done" });
};

describe("hu205_build_opens_the_pr_and_arms_nothing", () => {
	it("opens and links the PR at Build, without closing the Todo, before anything arms", async () => {
		const t = setup({ kind: "typed" });

		await built(t);

		expect(t.calls).toContain("push hum/1");
		expect(t.calls).toContain("open hum/1->main");
		expect(t.calls).toContain("link 1 #7 no-close");
		expect(t.calls.indexOf("link 1 #7 no-close")).toBeLessThan(t.calls.indexOf("arm 7"));
	});

	it("opens nothing where the base needs no PR", async () => {
		const t = setup({ kind: "typed", requiresPr: false });

		await built(t);

		expect(t.calls.some((call) => call.startsWith("open"))).toBe(false);
	});
});

describe("hu205_merge_arms_auto_merge", () => {
	it("arms the PR Build opened and opens no second one", async () => {
		const t = setup({ kind: "typed" });

		await built(t);

		expect(t.calls.filter((call) => call.startsWith("open"))).toHaveLength(1);
		expect(t.calls).toContain("arm 7");
		expect(t.calls.indexOf("open hum/1->main")).toBeLessThan(t.calls.indexOf("arm 7"));
	});
});
