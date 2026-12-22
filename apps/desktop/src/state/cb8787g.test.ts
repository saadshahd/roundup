import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";

import { expect, it } from "vitest";

const SRC = join(__dirname, "..");

const DAEMON_GUARDS = join(SRC, "../../../crates", ["ru", "pd"].join(""), "src/cb8787_tests.rs");

const SUBSCRIBED = ["state/rail.ts", "state/worktrees.ts"];

const IS_READ = /\.(tree|list|resources|worktreeState)$/;

const sources = (dir: string): string[] =>
  readdirSync(dir, { withFileTypes: true }).flatMap(entry => {
    const path = join(dir, entry.name);

    if (entry.isDirectory()) return sources(path);

    return /\.tsx?$/.test(entry.name) && !/\.test\./.test(entry.name) ? [path] : [];
  });

const names = (text: string, pattern: RegExp) => [...text.matchAll(pattern)].flatMap(match => match[1] ?? []);

it("cb8787g_every_timed_app_read_has_a_guard", () => {
  const timed = sources(SRC).filter(path => readFileSync(path, "utf8").includes("setInterval(") || SUBSCRIBED.some(name => path.endsWith(name)));
  const called = new Set(timed.flatMap(path => names(readFileSync(path, "utf8"), /\.rpc\("([a-z]+\.[A-Za-z]+)"/g)).filter(name => IS_READ.test(name)));
  const guarded = new Set(names(readFileSync(DAEMON_GUARDS, "utf8"), /\(\s*"([a-z]+\.[A-Za-z]+)",\s*(?:None|Some)\b/g));

  expect(called.size).toBeGreaterThan(0);
  expect([...called].filter(name => !guarded.has(name))).toEqual([]);
});
