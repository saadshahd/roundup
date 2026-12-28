import { describe, expect, it } from "vitest";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import type { Tally } from "../src/saved.ts";
import { buttonsOf } from "./panel.ts";
import { frame, setup } from "./pr.ts";

const facts = (panel: Panel | undefined, id = 1): Record<string, string> => {
	const element = panel?.elements[`wait-${id}-facts`];

	return element?.kind === "facts" ? Object.fromEntries(element.rows.map((row) => [row.label, row.value])) : {};
};

const landing = async (tally?: Tally, body?: string) => {
	const t = setup({ tally, body });

	await t.runs.owned(1);

	return { t, said: facts(t.panel())["Will it land?"] };
};

describe("HU158", () => {
	it("hu158_the_detail_part_order", async () => {
		const t = setup();

		await t.runs.owned(1);

		const row = t.panel()?.elements["wait-1"];
		const parts = row?.kind === "wait-row" ? row.children.map((id) => id.replace("wait-1-", "")) : [];

		expect(parts).toEqual(["kind", "title", "now", "actions", "facts", "path"]);
	});

	it("hu158_holds_it_and_you_facts", async () => {
		const t = setup();

		await t.runs.owned(1);

		const held = t.panel()?.elements["wait-1-facts"];

		expect(held?.kind === "facts" ? held.rows[0] : undefined).toMatchObject({ label: "Holds it", value: "#1 Review" });
		expect(facts(t.panel())).toMatchObject({ You: "Nothing for you to do." });
	});

	it("hu158_will_it_land_no_ended_todo_of_the_kind", async () => {
		expect((await landing()).said).toBe("Not certain. hum has no ended loop Todo to count from yet.");
	});

	it("hu158_will_it_land_no_review_step_no_pr", async () => {
		const t = setup({ kind: "plain", requiresPr: false });

		await t.runs.owned(1);

		expect(facts(t.panel())["Will it land?"]).toBe("No. It will end as \"Merged, not reviewed\".");
	});

	it("hu158_will_it_land_no_review_step_a_pr", async () => {
		const t = setup({ kind: "plain", requiresPr: true });

		await t.runs.owned(1);

		expect(facts(t.panel())["Will it land?"]).toBe("Not certain. It has no review step, so only a review on GitHub makes it land.");
	});

	it("hu158_the_count_prefix", async () => {
		const said = async (ended: number, landed: number) => (await landing({ loop: { ended, landed } })).said;

		expect(await said(10, 8)).toBe("Likely. 8 of 10 loop Todos have landed.");
		expect(await said(9, 9)).toBe("Likely, on little evidence. 9 of 9 loop Todos have landed.");
		expect(await said(2, 2)).toBe("Likely, on little evidence. 2 of 2 loop Todos have landed.");
		expect(await said(1, 1)).toBe("Not certain. 1 of 1 loop Todos have landed.");
		expect(await said(10, 7)).toBe("Not certain. 7 of 10 loop Todos have landed.");
	});

	it("hu158_a_todo_is_counted_once_when_it_ends", async () => {
		const t = setup();

		await t.follow();
		await t.runs.pr(1, frame({ state: "merged", approved: true }));
		await t.runs.pr(1, frame({ state: "merged", approved: true }));

		expect(t.kept.tally).toEqual({ loop: { ended: 1, landed: 1 } });
	});

	it("hu158_giving_back_removes_the_count", async () => {
		const t = setup();

		await t.runs.owned(1);
		await t.runs.halted(1);

		expect(t.kept.tally).toEqual({ loop: { ended: 1, landed: 0 } });

		await t.runs.returned(1);

		expect(t.kept.tally).toEqual({ loop: { ended: 0, landed: 0 } });
	});

	it("hu158_the_icons_and_files_stay", async () => {
		const t = setup();

		await t.follow();

		expect(buttonsOf(t.panel(), "wait-1").map((button) => button.label)).toContain("Stop");
	});
});
