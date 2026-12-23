import { cleanup, fireEvent, render, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { LinksView, specOf } from "../links/catalogue";
import { copy } from "../links/copy";
import terminal from "./styles.css?raw";
import links from "../links/styles.css?raw";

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

  const header = rule(links, ".links-header");

  expect(px(prop(header, "inset-block-start") ?? "") + px("var(--space-5)")).toBeLessThanOrEqual(inset);

  const line = rule(terminal, ".pane-over");

  within(prop(line, "inset-block-start"), prop(line, "block-size"));
  const find = rule(terminal, ".pane .terminal-find,\n.bubble .terminal-find");

  expect(prop(find, "top")).toBe("0");
  within("0", prop(find, "block-size"));
  within(prop(rule(terminal, ".pane .pane-latest"), "top"), "var(--space-5)");
  expect(prop(rule(terminal, ".bubble"), "--terminal-inset")).toBe("var(--space-6)");
  expect(terminal).not.toMatch(/\.terminal-find[^{]*\{[^}]*bottom:/);
  expect(terminal).not.toContain("--over-row");
  expect(prop(rule(terminal, ".pane .xterm"), "padding-top")).toBe("var(--terminal-inset)");
});

afterEach(cleanup);

it("lh13_the_plus_n_reveal_is_one_row_beside_the_count_inside_the_inset", async () => {
  expect(prop(rule(links, ".links-header"), "flex-wrap")).toBe("nowrap");
  expect(prop(rule(links, ".app-popover.links-popover"), "flex-wrap")).toBe("nowrap");
  expect(prop(rule(links, ".app-popover.links-popover"), "padding")).toBe("var(--space-1)");

  const entries = Array.from({ length: 6 }, (_, n) => ({ kind: "asked" as const, url: `https://example.test/${n}`, tooltip: `asked ${n}` }));

  render(() => <div class="links-header"><LinksView spec={specOf({ entries })} env={{ editor() {}, terminal() {}, open() {}, file() {}, made() {} }} shown={0} /></div>);
  const count = screen.getByRole("button", { name: copy.moreName(8) });
  const header = count.closest<HTMLElement>(".links-header");
  const box = (left: number, width: number) => new DOMRect(left, 38, width, 32);

  if (!header) throw new Error("no header");

  header.getBoundingClientRect = () => box(100, 200);
  count.getBoundingClientRect = () => box(270, 30);
  fireEvent.click(count);

  const popover = await waitFor(() => {
    const found = document.querySelector<HTMLElement>(".links-popover");

    if (!found) throw new Error("not open");

    return found;
  });

  expect(popover.getAttribute("data-side")).toBe("left");
  expect(popover.querySelectorAll("button").length).toBe(8);
  await waitFor(() => expect(popover.style.getPropertyValue("--anchor-width")).toBe("200px"));
});

it("lh14_the_open_reveal_intersects_no_text_row", async () => {
  const popover = rule(links, ".app-popover.links-popover");
  const header = rule(links, ".links-header");
  const icon = px("var(--space-5)");
  const entries = Array.from({ length: 6 }, (_, n) => ({ kind: "asked" as const, url: `https://example.test/${n}`, tooltip: `asked ${n}` }));

  expect(prop(popover, "margin-block-start")).toBeUndefined();
  expect(prop(popover, "margin")).toBeUndefined();
  expect(prop(popover, "flex-wrap")).toBe("nowrap");

  const height = icon + 2 * px(prop(popover, "padding") ?? "");
  const top = px(prop(header, "inset-block-start") ?? "") + icon / 2 - height / 2;

  expect(top).toBeGreaterThanOrEqual(0);
  expect(top + height).toBeLessThanOrEqual(inset);

  render(() => <div class="links-header"><LinksView spec={specOf({ entries })} env={{ editor() {}, terminal() {}, open() {}, file() {}, made() {} }} shown={0} /></div>);
  fireEvent.click(screen.getByRole("button", { name: copy.moreName(8) }));

  const open = await waitFor(() => {
    const found = document.querySelector<HTMLElement>(".links-popover");

    if (!found) throw new Error("not open");

    return found;
  });

  expect(open.getAttribute("data-side")).toBe("left");
  expect(open.querySelectorAll("button").length).toBe(8);
});
