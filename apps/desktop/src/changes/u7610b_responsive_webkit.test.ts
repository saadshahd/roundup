import { execFileSync } from "node:child_process";
import { mkdir, rm } from "node:fs/promises";
import { join } from "node:path";
import { chromium, webkit, type Browser } from "playwright";
import { afterAll, beforeAll, expect, it } from "vitest";
import { appServer, startAppServer, type AppServer } from "../testing/appServer";
import { chromePath } from "../testing/chromePage";

let server: AppServer;

let based: Promise<AppServer> | undefined;

let checkout = "";

const REPO = join(process.cwd(), "../..");

const git = (...args: string[]) => execFileSync("git", args, { cwd: REPO, encoding: "utf8" }).trim();

const startBase = async () => {
  checkout = join(REPO, "target", `responsive-base-${process.pid}`);
  await mkdir(join(REPO, "target"), { recursive: true });
  git("worktree", "add", "--detach", checkout, git("rev-parse", "--verify", `${process.env["BASE"] || git("merge-base", "origin/main", "HEAD")}^{commit}`));
  execFileSync("pnpm", ["install", "--frozen-lockfile", "--prefer-offline", "--ignore-scripts"], { cwd: checkout, stdio: "ignore" });

  return startAppServer({ root: join(checkout, "apps/desktop") });
};

const baseServer = () => based ??= startBase();

beforeAll(async () => { server = await appServer(); }, 300_000);

afterAll(async () => {
  await (await based)?.close();
  await server?.close();

  if (checkout) {
    await rm(checkout, { recursive: true, force: true });
    git("worktree", "prune");
  }
});

const RUNS = 10;

const LIMIT = 200;

const typical = (runs: readonly number[]) => [...runs].sort((a, b) => a - b).at(Math.floor(runs.length / 2)) ?? 0;

const responsiveVerdict = (base: number, head: number) => head < LIMIT || (base >= LIMIT && head <= base * 1.1);

const longestBlock = async (engine: Browser, origin: AppServer, query = "dense") => {
  const context = await engine.newContext();

  try {
    const page = await context.newPage();

    await page.goto(new URL(`/src/changes/u2540.html?${query}`, origin.resolvedUrls.local[0]).href);
    await page.evaluate(`(async () => {
      const chunks = await import("/src/changes/chunks.ts");

      await chunks.loadReader();
    })()`);
    await page.evaluate(() => {
      window.__fake.app.handlers["agent.ownedChanges"] = () => ({ groups: [{ repo: "/p", checkout: "/p", branch: "main", base: "main", base_commit: "1111111", files: [{ path: "a.ts", status: "modified", line: 1, counts: { added: 10000, removed: 10000 }, blob: null }] }] });
      window.__fake.setStatus("agent-1", "idle", "idle");
    });

    await page.hover(".rail-row:has(.changes-icon) >> nth=0");
    await page.click(".changes-icon");
    await page.waitForSelector(".changes-side .changes-tree [data-row]");
    await page.getByRole("button", { name: "Close changes" }).click();
    await page.waitForSelector(".changes-side", { state: "detached" });
    await page.waitForTimeout(1000);

    const beat = await page.evaluateHandle(() => {
      const gaps = { longest: 0 };
      let last = performance.now();

      setInterval(() => {
        const now = performance.now();

        gaps.longest = Math.max(gaps.longest, now - last - 10);
        last = now;
      }, 10);

      return gaps;
    });

    await page.hover(".rail-row:has(.changes-icon) >> nth=0");
    await page.click(".changes-icon");
    await page.waitForSelector(".changes-side .changes-tree [data-row]");
    await page.waitForTimeout(1000);

    return await beat.evaluate(gaps => gaps.longest);
  } finally {
    await context.close();
  }
};

it.each([["Chromium", chromium], ["WebKit", webkit]] as const)("u7610b_a_ten_thousand_line_rewrite_keeps_the_page_responsive (%s)", async (_name, type) => {
  const executablePath = type === chromium ? chromePath() : undefined;
  const engine: Browser = await (executablePath === undefined ? type.launch() : type.launch({ executablePath }));

  try {
    const head: number[] = [];
    // The median is under the limit as soon as most of RUNS are, and then no base run changes the verdict.
    const passed = () => head.filter(block => block < LIMIT).length > RUNS / 2;

    while (head.length < RUNS && !passed()) head.push(await longestBlock(engine, server));

    if (passed()) return console.log(`u7610b ${_name}: ${head.join(", ")} ms, most under ${LIMIT} ms`);
    const origin = await baseServer();
    const base: number[] = [];

    for (let run = 0; run < RUNS; run++) base.push(await longestBlock(engine, origin));

    const [typicalBase, typicalHead] = [typical(base), typical(head)];

    console.log(`u7610b ${_name}: longest task per run, median base ${typicalBase} ms, head ${typicalHead} ms; worst base ${Math.max(...base)} ms, head ${Math.max(...head)} ms`);
    expect(responsiveVerdict(typicalBase, typicalHead), `head ${typicalHead} ms against base ${typicalBase} ms`).toBe(true);
  } finally {
    await engine.close();
  }
}, 600_000);

it("u7610b_the_verdict_fails_a_head_slower_than_its_base_and_forgives_a_loaded_runner", () => {
  expect(responsiveVerdict(150, 199)).toBe(true);
  expect(responsiveVerdict(50, 200)).toBe(false);
  expect(responsiveVerdict(199, 230)).toBe(false);
  expect(responsiveVerdict(214, 235)).toBe(true);
  expect(responsiveVerdict(214, 236)).toBe(false);
  expect(responsiveVerdict(300, 100)).toBe(true);
});

type Frame = { at: number; state: string; out: number };

type Motion = { before: string; cut: number; early: number; tasks: { at: number; length: number }[]; finished: number; firstFrame: number; frames: Frame[]; longest: number };

const motionOf = async (engine: Browser, query: string, direction: "open" | "close") => {
  const context = await engine.newContext();

  try {
    const page = await context.newPage();

    await page.goto(new URL(`/src/changes/u2540.html?${query}&motion`, server.resolvedUrls.local[0]).href);
    await page.evaluate(`(async () => { await (await import("/src/changes/chunks.ts")).loadReader(); })()`);
    await page.evaluate(() => { window.__fake.setStatus("agent-1", "idle", "idle"); });

    await page.hover(".rail-row:has(.changes-icon) >> nth=0");
    await page.click(".changes-icon");
    await page.waitForSelector(".changes-side .changes-tree [data-row]");
    await page.waitForSelector("diffs-container");
    await page.getByRole("button", { name: "Close changes" }).click();
    await page.waitForSelector(".changes-side", { state: "detached" });
    await page.waitForTimeout(1000);

    if (direction === "close") {
      await page.hover(".rail-row:has(.changes-icon) >> nth=0");
      await page.click(".changes-icon");
      await page.waitForSelector("diffs-container");
      await page.waitForTimeout(1000);
    }

    return await page.evaluate(opening => new Promise<Motion>(resolve => {
      const marks = { finished: -1 };
      const frames: Frame[] = [];
      const tasks: { at: number; length: number }[] = [];
      let start = 0;

      new PerformanceObserver(list => { for (const entry of list.getEntries()) tasks.push({ at: entry.startTime - start, length: entry.duration }); }).observe({ type: "longtask" });

      const original = document.startViewTransition.bind(document);

      document.startViewTransition = update => {
        const transition = original(update);

        void transition.finished.then(() => { marks.finished = performance.now() - start; });

        return transition;
      };

      const stateOf = () => `${document.querySelector(".changes-view:not([hidden])") ? "view" : "terminal"}${document.querySelector(".changes-tree [data-row]") ? "+rows" : ""}${document.querySelector("diffs-container") ? "+code" : ""}`;

      const outOf = () => Math.max(0, ...document.getAnimations().filter(animation => animation instanceof CSSTransition && animation.transitionProperty === "transform").map(animation => animation.effect?.getComputedTiming().progress ?? 0));

      const frame = (now: number) => {
        frames.push({ at: now - start, state: stateOf(), out: outOf() });

        // A second cut would follow the slide at once, so the watch ends 500 ms after it.
        if (now - start < 2500 && (marks.finished < 0 || now - start < marks.finished + 500)) requestAnimationFrame(frame); else {
          const cut = frames.find(each => each.state !== before)?.at ?? -1;
          const after = frames.filter(each => each.at >= cut);

          resolve({ before, cut, early: frames.filter(each => each.at < cut).length, tasks, finished: marks.finished, firstFrame: after[0]?.out ?? -1, frames, longest: Math.max(0, ...tasks.flatMap(task => task.at <= cut ? [task.length] : [])) });
        }
      };

      const before = stateOf();

      start = performance.now();
      (opening ? document.querySelector<HTMLElement>(".changes-icon") : document.querySelector<HTMLElement>("button[aria-label='Close changes']"))?.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 }));
      requestAnimationFrame(frame);
    }), direction === "open");
  } finally {
    await context.close();
  }
};

it.each([["normal", "normal"], ["dense", "dense"]] as const)("u7610b_responsive_webkit the ?motion case: the open and the close hold, cut once and slide (%s, Chromium)", async (_name, query) => {
  const executablePath = chromePath();
  const engine = await (executablePath === undefined ? chromium.launch() : chromium.launch({ executablePath }));

  try {
    for (const direction of ["open", "close"] as const) {
      const run = await motionOf(engine, query, direction);
      const after = run.frames.filter(frame => frame.at >= run.cut);
      const states = after.map(frame => frame.state).filter((state, index, all) => index === 0 || state !== all[index - 1]);

      expect(run.cut, `${direction} cut`).toBeGreaterThanOrEqual(0);
      expect(run.early, `${direction} frames painted before the cut`).toBeLessThanOrEqual(1);
      expect(run.cut, `${direction} cut time`).toBeLessThanOrEqual(200);
      expect(run.longest, `${direction} longest task in the hold`).toBeLessThanOrEqual(50);
      expect(states.length, `${direction} centre states ${states.join(" > ")}`).toBeLessThanOrEqual(2);
      expect(run.firstFrame, `${direction} first frame out`).toBeLessThanOrEqual(0.25);
      expect(run.finished - run.cut, `${direction} finished after the cut`).toBeLessThanOrEqual(20);
    }
  } finally {
    await engine.close();
  }
}, 120_000);
