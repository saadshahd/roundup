import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

type Setting = { name: string; when?: { setting: string; equals: string } };

// SAFETY: the manifest is the checked-in file whose settings array the panel reads.
const manifest = JSON.parse(readFileSync(new URL("../rup-extension.json", import.meta.url), "utf8")) as { settings: Setting[] };

const shown = (runsOn: string) => manifest.settings.filter((s) => !s.when || (s.when.setting === "runsOn" && s.when.equals === runsOn)).map((s) => s.name);

describe("HU119", () => {
	it("hu119_the_app_settings_show_only_on_github_ci", () => {
		expect(shown("This Mac")).not.toContain("prAppClientId");
		expect(shown("This Mac")).not.toContain("prAppKeySecret");
		expect(shown("GitHub CI")).toEqual(expect.arrayContaining(["prAppClientId", "prAppKeySecret"]));
	});

	it("hu119_every_ci_only_setting_hides_on_this_mac", () => {
		const hidden = ["ciRetryCap", "noteToCiAgent", "continueCiOnMac", "prAppClientId", "prAppKeySecret"];
		expect(shown("This Mac").filter((n) => hidden.includes(n))).toEqual([]);
		expect(shown("GitHub CI")).toEqual(manifest.settings.map((s) => s.name));
	});
});
