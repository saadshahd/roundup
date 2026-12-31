import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, it } from "vitest";

const rules = readFileSync(join(__dirname, "parts.css"), "utf8").split("\n").filter(line => line.includes("{"));

const selectorOf = (line: string) => line.slice(0, line.indexOf("{")).trim();

it("hu236_a_lead_header_keeps_its_margin_in_other_extensions", () => {
  const margin = rules.find(line => line.includes(".panel-header[data-lead])) :is(.panel-control, .panel-segments)") && line.includes("margin-block-end: var(--space-5)"));
  expect(margin).toBeDefined();
  expect(selectorOf(margin ?? "")).not.toContain("data-extension");
});

it("hu236_drawn_selectors_are_scoped_to_hum", () => {
  const columns = rules.map(selectorOf).filter(selector => selector.includes("[data-columns]"));
  expect(columns.length).toBeGreaterThan(0);

  for (const selector of columns) expect(selector).toContain('[data-extension="hum"]');
});
