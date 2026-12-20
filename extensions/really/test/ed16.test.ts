import { describe, expect, it } from "vitest";
import manifest from "../rup-extension.json" with { type: "json" };

const setting = (name: string) =>
  manifest.settings.find((declared) => declared.name === name);

describe("ED16 the manifest declares every setting the Extension reads, each point on", () => {
  it("ed16_each_point_the_extension_answers_has_one_toggle_on_by_default", () => {
    for (const name of ["stopJudge", "permissionAdvice"])
      expect(setting(name)).toMatchObject({ type: "bool", default: true });
  });

  it("ed16_no_shadow_key_variable_or_folder_setting", () => {
    for (const name of [
      "stopJudgeShadow",
      "permissionAdviceShadow",
      "keyVariable",
      "recordings",
    ])
      expect(setting(name)).toBeUndefined();
  });

  it("ed16_the_model_has_a_default", () => {
    expect(setting("model")).toMatchObject({
      type: "text",
      default: "typesafe/jev-latest",
    });
  });
});
