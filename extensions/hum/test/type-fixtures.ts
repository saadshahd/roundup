import type { Step, Type } from "../src/type.ts";

export const step = (id: string, name: string, who: Step["who"], extra: Partial<Step> = {}): Step => {
	const made: Step = { id, name, does: name, who };

	if (who === "Agent") made.prompt = `Do ${name}`;

	return { ...made, ...extra };
};

const ask = step("ask", "Ask", "You");

const build = step("build", "Build and open a PR", "Agent");

const checks = step("checks", "Checks", "GitHub", { fails: "build" });

const review = step("review", "Review", "hum", { fails: "build" });

const merge = step("merge", "Merge", "hum");

export const change: Type = { name: "Change", end: "merged", steps: [ask, step("issue", "Issue", "Agent"), build, checks, review, merge] };

export const draftFirst: Type = {
	name: "Draft first",
	end: "merged",
	steps: [ask, step("draft", "Draft", "Agent"), step("pick", "Pick", "You", { fails: "draft" }), step("issue", "Issue", "Agent"), { ...build, same: { type: "Change", step: "build" } }, { ...checks, same: { type: "Change", step: "checks" } }, { ...review, same: { type: "Change", step: "review" } }, { ...merge, same: { type: "Change", step: "merge" } }],
};

export const findOut: Type = {
	name: "Find out",
	end: "answer",
	steps: [ask, step("look", "Look into it", "Agent"), step("pad", "Write a Pad", "Agent", { optional: "when the answer is long" }), step("read", "Read it", "You", { fails: "look" })],
};
