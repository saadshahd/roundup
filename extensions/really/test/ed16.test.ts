import { describe, expect, it } from "vitest";
import manifest from "../rup-extension.json" with { type: "json" };

const setting = (name: string) =>
  manifest.settings.find((declared) => declared.name === name);

describe("ED16 the manifest declares every setting the Extension reads, each point on", () => {
  it("ed16_no_shadow_key_variable_or_folder_setting", () => {
    for (const name of [
      "stopJudgeShadow",
      "permissionAdviceShadow",
      "keyVariable",
      "recordings",
    ])
      expect(setting(name)).toBeUndefined();
  });
});
