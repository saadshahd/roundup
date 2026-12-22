import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, it } from "vitest";

const here = import.meta.dirname;

const files = (dir: string): string[] => readdirSync(dir, { withFileTypes: true }).flatMap(entry => entry.isDirectory() ? files(join(dir, entry.name)) : [join(dir, entry.name)]);

it("u8891c_every_img_carries_a_size", () => {
  const all = files(here);
  const sheets = all.filter(file => file.endsWith(".css")).map(file => readFileSync(file, "utf8")).join("\n");

  // u5561aBrowser.tsx holds `<img` only inside a markdown string it feeds the sanitiser.
  const bare = all.filter(file => file.endsWith(".tsx") && !/\.test\.tsx$|u5561aBrowser/.test(file)).flatMap(file =>
    [...readFileSync(file, "utf8").matchAll(/<img\b[^>]*>/g)].map(match => ({ file, tag: match[0] })))
    .filter(({ tag }) => !(/\bwidth=/.test(tag) && /\bheight=/.test(tag)) && !sized(tag, sheets));

  expect(bare).toEqual([]);
});

const sized = (tag: string, sheets: string): boolean => (/class="([^"]*)"/.exec(tag)?.[1] ?? "").split(/\s+/).some(name =>
  name !== "" && new RegExp(`\\.${name}\\b[^{]*\\{[^}]*aspect-ratio`).test(sheets));
