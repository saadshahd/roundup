import { execFileSync } from "node:child_process";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright";
import type { Browser } from "playwright";
import { build, preview } from "vite";
import { expect, it } from "vitest";
import { chromePath } from "../testing/chromePage";
import { judgeStart, repeatStart } from "./startMeasure";
import type { StartReadings } from "./startMeasure";
import { measureStart } from "./startRun";

const LOADS = 30;

const HARNESS = "/harness.html";

const REPO = join(process.cwd(), "../..");

const git = (...args: string[]) => execFileSync("git", args, { cwd: REPO, encoding: "utf8" }).trim();

const baseCommit = () => git("rev-parse", "--verify", `${process.env["BASE"] || git("merge-base", "origin/main", "HEAD")}^{commit}`);

const buildHarness = async (app: string, dist: string) => {
  const mode = process.env["NODE_ENV"];

  process.env["NODE_ENV"] = "production";

  try {
    await build({ configFile: join(app, "vite.config.ts"), root: app, logLevel: "silent", build: { outDir: dist, emptyOutDir: true, rolldownOptions: { input: { harness: join(app, HARNESS) } } } });
  } finally {
    process.env["NODE_ENV"] = mode;
  }
};

const serve = async (app: string, dist: string) => {
  const server = await preview({ root: app, configFile: false, logLevel: "silent", build: { outDir: dist }, preview: { port: 0, host: "127.0.0.1" } });

  return { server, origin: server.resolvedUrls?.local[0] ?? "" };
};

const stopwatch = () => {
  const timingsMs: Record<string, number> = {};

  const timed = async <T>(phase: string, run: () => Promise<T>) => {
    const start = performance.now();
    const result = await run();

    timingsMs[phase] = Math.round(performance.now() - start);
    console.log(`${phase} took ${timingsMs[phase]} ms`);

    return result;
  };

  return { timed, timingsMs };
};

it("r8935d_the_first_rail_row_and_first_opens_stay_within_10_percent_of_the_merge_base_in_one_chromium_job", { timeout: 480_000, retry: 0 }, async () => {
  const found = chromePath();

  if (!found) throw new Error("R8935d needs Chromium: an unmeasured stage is exit 2, never a pass");

  const scratch = await mkdtemp(join(tmpdir(), "roundup-start-"));
  const checkout = join(REPO, "target", `start-base-${process.pid}`);
  let browser: Browser | undefined;
  const { timed, timingsMs } = stopwatch();
  const servers: Awaited<ReturnType<typeof preview>>[] = [];

  try {
    const baseApp = join(checkout, "apps/desktop");

    await timed("builds", async () => {
      await mkdir(join(REPO, "target"), { recursive: true });
      git("worktree", "add", "--detach", checkout, baseCommit());
      execFileSync("pnpm", ["install", "--frozen-lockfile", "--prefer-offline", "--ignore-scripts"], { cwd: checkout, stdio: "ignore" });
      await buildHarness(baseApp, join(scratch, "base"));
      await buildHarness(process.cwd(), join(scratch, "head"));
    });

    const base = await serve(baseApp, join(scratch, "base"));
    const head = await serve(process.cwd(), join(scratch, "head"));

    servers.push(base.server, head.server);
    const chrome = await chromium.launch({ executablePath: found });

    browser = chrome;

    const origins = { base: base.origin, head: head.origin };
    const first = await timed("first", () => measureStart(chrome, origins, LOADS));
    const unconfirmed = ["firstRailRow", "pad", "todo", "changes"] as const;
    const repeats = await timed(`repeat ${unconfirmed.join(" ") || "nothing"}`, () => repeatStart(unconfirmed, (loads, stages) => measureStart(chrome, origins, loads, stages)));

    const report = { ...judgeStart(first, repeats), timingsMs };

    await writeFile(join(REPO, "target", "start-measure.json"), JSON.stringify(report, null, 2));
    console.log(JSON.stringify(report, null, 2));
    expect(report.exit, report.diagnostic.join("\n")).toBe(0);
  } finally {
    await browser?.close();
    await Promise.all(servers.map(server => server.close()));
    await rm(scratch, { recursive: true, force: true });
    await rm(checkout, { recursive: true, force: true });
    git("worktree", "prune");
  }
});

it("r8935d_a_stage_with_no_reading_exits_2_and_head_over_10_percent_slower_than_base_exits_1", () => {
  const readings = (rail: number, pad: number, todo: number, changes: number): StartReadings => ({ firstRailRowMs: [rail], clickToLayoutMs: { pad: [pad], todo: [todo], changes: [changes] } });
  const slowStart = (values: StartReadings): StartReadings => ({ ...values, clickToLayoutMs: { ...values.clickToLayoutMs, pad: [100, 100, 100, 100, 500] } });
  const base = readings(800, 100, 100, 100);

  expect(judgeStart({ base, head: readings(800, 100, 100, 100) }).exit).toBe(0);
  expect(judgeStart({ base, head: readings(800, 100, 100, 100) }).overTarget).toHaveLength(4);
  expect(judgeStart({ base, head: readings(880, 110, 110, 110) }).exit).toBe(0);
  expect(judgeStart({ base, head: readings(881, 100, 100, 100) }).exit).toBe(1);
  expect(judgeStart({ base, head: readings(800, 100, 100, 111) }).exit).toBe(1);
  expect(judgeStart({ base, head: { ...readings(800, 100, 100, 100), clickToLayoutMs: { pad: [100], todo: [], changes: [100] } } }).exit).toBe(2);
  expect(judgeStart({ base: { ...base, firstRailRowMs: [] }, head: readings(800, 100, 100, 100) }).exit).toBe(2);
  expect(judgeStart({ base: slowStart(base), head: slowStart(base) }).exit).toBe(0);
  expect(judgeStart({ base: slowStart(base), head: { ...base, clickToLayoutMs: { ...base.clickToLayoutMs, pad: [100, 100, 100, 100, 5000] } } }).exit).toBe(1);
  expect(judgeStart({ base, head: slowStart(base) }).exit).toBe(1);
  expect(judgeStart({ base: readings(250, 10, 10, 10), head: readings(250, 10, 10, 10) }).overTarget).toEqual([]);
});
