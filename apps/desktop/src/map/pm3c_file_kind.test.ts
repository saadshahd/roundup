import { expect, it } from "vitest";
import { type FileKind, kindOf } from "./fileKind";

const SAMPLES: [string, FileKind][] = [
  ["vendor/x/a.rs", "vendored"], ["web/node_modules/a/b.ts", "vendored"],
  ["src/generated/api.ts", "generated"],
  ["src/__tests__/a.ts", "tests"], ["src/a.test.ts", "tests"], ["src/a_spec.rs", "tests"], ["src/tests.rs", "tests"], ["src/test_a.py", "tests"], ["tests/fixtures/a.json", "tests"],
  ["docs/shot.PNG", "media"],
  ["src/a.scss", "styling"],
  ["package.json", "config"], ["crates/a/Cargo.toml", "config"], ["vite.config.ts", "config"], [".github/workflows/a.yml", "config"], [".env", "config"], ["src/.env", "other"],
  ["README.md", "docs"], ["loop/a.py", "scripts"], ["data/a.csv", "data"], ["src/a.tsx", "code"], ["LICENSE", "other"],
];

it("pm3c_each_rule_reads_the_kind_from_the_path_alone", () => {
  for (const [path, kind] of SAMPLES) expect([path, kindOf(path)]).toEqual([path, kind]);
});

it("pm3c_the_first_matching_rule_wins", () => {
  expect(kindOf("vendor/generated/tests/a.rs")).toBe("vendored");
  expect(kindOf("generated/tests/a.rs")).toBe("generated");
  expect(kindOf("tests/a.png")).toBe("tests");
  expect(kindOf("a.config.json")).toBe("config");
  expect(kindOf("a.test.css")).toBe("tests");
});

it("pm3c_case_is_ignored", () => {
  expect(kindOf("Vendor/A.RS")).toBe("vendored");
  expect(kindOf("src/A.TEST.TS")).toBe("tests");
  expect(kindOf("Makefile")).toBe("config");
  expect(kindOf("docs/SHOT.PNG")).toBe("media");
});
