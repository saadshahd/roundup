import { describe, expect, it } from "vitest";
import kept from "./panels.json" with { type: "json" };
import { drawn } from "./panels.ts";

describe("JR37", () => {
	it("jr37_the_kept_panels_are_what_the_extension_draws", async () => {
		expect(kept, "draw them again with `npm run panels`").toEqual(await drawn());
	});
});
