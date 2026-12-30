import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, it } from "vitest";

it("u5557b_every_chip_uses_keychip", () => {
  const source = join(import.meta.dirname, "..");

  const emitters = readdirSync(source, { recursive: true, encoding: "utf8" })
    .filter(path => /\.tsx?$/.test(path) && !/\.test\./.test(path))
    .filter(path => /<kbd\b|createElement\(["']kbd/.test(readFileSync(join(source, path), "utf8")));

  expect(emitters).toEqual(["keys/KeyChip.tsx"]);
});
