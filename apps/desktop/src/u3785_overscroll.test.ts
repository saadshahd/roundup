import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, it } from "vitest";

const css = (path: string) => readFileSync(join(import.meta.dirname, path), "utf8");

const block = (sheet: string, selector: string) =>
  sheet.match(new RegExp(`${selector.replace(/[.():]/g, "\\$&")}\\s*\\{([^}]*)\\}`))?.[1] ?? "";

const scrollRule = (sheet: string, selector: string) =>
  [...sheet.matchAll(new RegExp(`${selector.replace(/[.():]/g, "\\$&")}\\s*\\{([^}]*)\\}`, "g"))]
    .map((match) => match[1] ?? "")
    .find((rule) => /overflow(?:-[xy])?:\s*(?:auto|scroll)\b/.test(rule)) ?? "";

it("u3785_window_and_scroll_areas_hold_their_overscroll", () => {
  const window = block(css("styles.css"), "html,\nbody,\n#root");
  expect(window).toMatch(/overflow:\s*hidden/);
  expect(window).toMatch(/overscroll-behavior:\s*none/);

  expect(block(css("terminal/styles.css"), ".xterm .xterm-viewport")).toMatch(/overscroll-behavior:\s*contain/);
});

it("u3785_pad_non_board_scrollers_chain_vertical_wheel_into_the_pad", () => {
  const wrappers = [
    ["pads/editor.css", ".milkdown .tableWrapper"],
    ["pads/editor.css", ".milkdown .table-wrapper:has(col)"],
    ["ui/reading.styles.css", ".reading table"],
    ["pads/styles.css", ".visual-block pre"],
    ["pads/styles.css", ".pad-rich-editor .top-bar-inner"],
  ] as const;

  for (const [path, selector] of wrappers) {
    expect(scrollRule(css(path), selector), selector).toMatch(/overscroll-behavior:\s*contain auto/);
  }

  expect(scrollRule(css("pads/styles.css"), ".pad-editor")).toMatch(/overscroll-behavior:\s*contain\s*;/);
});
