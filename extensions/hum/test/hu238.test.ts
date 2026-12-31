import { readFileSync } from "node:fs";
import { afterEach, describe, expect, it } from "vitest";
import type { PathStep } from "../../../packages/contracts/generated/extension_board/PathStep";
import { pathOf } from "../src/path.ts";
import { Kind } from "../src/schema.ts";

const asked = Date.parse("2026-12-31T23:30:00Z");

const zone = process.env.TZ;

const label = (tz: string): PathStep["at"] => {
	process.env.TZ = tz;

	const kind = Kind.parse(JSON.parse(readFileSync(new URL("../defaults/kinds/docs.json", import.meta.url), "utf8")));
	const steps = pathOf({ todo: 1, kind, held: { kind, state: "building", left: { queued: asked } }, state: "building", done: false, turn: "agent", question: undefined, link: undefined });

	return steps[0]?.at;
};

afterEach(() => {
	if (zone === undefined) delete process.env.TZ;
	else process.env.TZ = zone;
});

describe("HU238", () => {
	it("hu238_the_asked_label_is_the_same_in_every_time_zone", () => {
		for (const tz of ["UTC", "Asia/Tokyo", "America/Los_Angeles"]) expect(label(tz)).toEqual({ kind: "label", text: "31 Dec 23:30" });
	});

	it("hu238_the_asked_label_keeps_its_utc_day", () => {
		expect(label("Pacific/Auckland")).toEqual({ kind: "label", text: "31 Dec 23:30" });
	});
});
