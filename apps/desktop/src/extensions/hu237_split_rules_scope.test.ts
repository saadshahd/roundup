import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, it } from "vitest";

const files = ["../buttons.css", "styles.css", "parts.css"];

const splitRules = (file: string) =>
  readFileSync(join(__dirname, file), "utf8")
    .split("\n")
    .filter(line => line.includes("{") && line.includes("[data-columns]"))
    .map(line => line.slice(0, line.indexOf("{")).trim());

it("hu237_split_rules_in_buttons_and_styles_are_scoped_to_hum", () => {
  for (const file of files) {
    const selectors = splitRules(file);
    expect(selectors.length).toBeGreaterThan(0);

    for (const selector of selectors) expect(selector).toContain('[data-extension="hum"]');
  }
});

it("hu237_hums_split_keeps_its_rules", () => {
  const selectors = splitRules("../buttons.css");
  expect(selectors).toContain('.extension-panel[data-extension="hum"]:has(.panel-split[data-columns]) button[data-button="primary"]');
  expect(splitRules("styles.css")).toContain('.extension-panel[data-extension="hum"]');
});
