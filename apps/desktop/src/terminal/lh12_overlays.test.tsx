import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, it } from "vitest";
import terminal from "./styles.css?raw";

const links = readFileSync(resolve(process.cwd(), "src/links/strip.css"), "utf8");

const space = { "--space-1": 4, "--space-2": 8, "--space-5": 24, "--space-6": 32 } satisfies Record<string, number>;

const rule = (sheet: string, selector: string): string => {
  const lines = `\n${sheet}`;
  const at = lines.indexOf(`\n${selector} {`);

  if (at < 0) throw new Error(`no rule ${selector}`);

  return lines.slice(at, lines.indexOf("}", at));
};

const px = (value: string): number => {
  const token = /var\((--space-\d)\)/.exec(value)?.[1];

  if (token === undefined) return value.trim() === "0" ? 0 : Number.NaN;

  return Object.entries(space).find(([name]) => name === token)?.[1] ?? Number.NaN;
};

const prop = (block: string, name: string): string | undefined => new RegExp(`\\n\\s*${name}:\\s*([^;]+);`).exec(block)?.[1];

const inset = px(prop(rule(terminal, ".pane-body"), "--terminal-inset") ?? "");

const within = (top: string | undefined, size: string | undefined): void => {
  const start = px(top ?? "0");
  const end = start + (size === "var(--terminal-inset)" ? inset : px(size ?? ""));

  expect(start).toBeGreaterThanOrEqual(0);
  expect(end).toBeLessThanOrEqual(inset);
};

it("lh12_no_overlay_on_the_terminal_intersects_a_text_row", () => {
  expect(inset).toBeGreaterThanOrEqual(px("var(--space-1)") * 2 + px("var(--space-5)"));

  const header = rule(links, ".link-strip");

  expect(px(prop(header, "inset-block-start") ?? "") + px("var(--space-5)")).toBeLessThanOrEqual(inset);

  const line = rule(terminal, ".pane-over");

  within(prop(line, "inset-block-start"), prop(line, "block-size"));
  within(prop(rule(terminal, ".pane .pane-latest"), "top"), "var(--space-5)");
  expect(prop(rule(terminal, ".bubble"), "--terminal-inset")).toBe("var(--space-6)");
  expect(terminal).not.toContain("--over-row");
  expect(prop(rule(terminal, ".pane .xterm"), "padding-top")).toBe("var(--terminal-inset)");
});
