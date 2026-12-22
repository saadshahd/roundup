import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, it } from "vitest";

const read = (path: string) => readFileSync(resolve(import.meta.dirname, path), "utf8");

it("u8890b_each_listed_scroller_calls_hold_place", () => {
  for (const path of ["rail/Rail.tsx", "shelf/Shelf.tsx", "inbox/Inbox.tsx", "pads/PadContent.tsx", "todos/TodoComments.tsx"]) expect(read(path), path).toMatch(/\bhold(?:ing)?Place\(/);
});
