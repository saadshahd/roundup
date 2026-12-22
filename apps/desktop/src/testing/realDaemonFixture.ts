import { test } from "vitest";
import { appServer } from "./appServer";
import type { AppServer } from "./appServer";
import { execFile, spawn, spawnSync } from "node:child_process";
import type { ChildProcess, SpawnOptions } from "node:child_process";
import { mkdir, mkdtemp, readFile, rm, stat, writeFile } from "node:fs/promises";
import { existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { promisify } from "node:util";
import { createServedApp } from "./realSeam";
import { basename, join, resolve } from "node:path";
import { configure } from "@testing-library/dom";
import { createServer } from "vite";
import type { ViteDevServer } from "vite";
import { realDaemon } from "./realDaemonPlugin";
import { configureClaude, routedClaude, startModel, takeSlot } from "./realModel";
import type { Model } from "./realModel";

const REPO = resolve(process.cwd(), "../..");

export type StartedDaemon = { daemon: ChildProcess; dir: string; dataDir: string; socket: string; base: string; model?: Model | undefined; restart: () => Promise<void>; stop: () => Promise<void> };

const served = async (base: string) => {
  for (let tries = 0; tries < 300; tries += 1) {
    const response = await fetch(`${base}/__daemon/open`).catch(() => null);

    if (response?.ok) return;
    await new Promise((done) => setTimeout(done, 100));
  }

  throw new Error("the dev server never served the Daemon routes");
};

const LOCK = join(tmpdir(), "roundup-cargo-build.lock");

/** Serializes workers while a fresh toolchain installs itself. */
const buildOnce = async () => {
  // CI setup already builds this checkout; rebuilding the binaries here cost 34.81 s.
  const receipt = process.env.GITHUB_ACTIONS === "true" && process.env.RUNNER_TEMP ? join(process.env.RUNNER_TEMP, "daemon.status") : undefined;

  if (receipt && existsSync(receipt)) {
    if ((await readFile(receipt, "utf8")).trim() !== "0") throw new Error("CI setup failed to build rupd and rup");
    await Promise.all(["rupd", "rup"].map(binary => stat(join(REPO, "target/debug", binary))));

    return;
  }

  for (;;) {
    try {
      await mkdir(LOCK);
      break;
    } catch {
      const age = await stat(LOCK).then((lock) => Date.now() - lock.mtimeMs, () => 0);

      if (age > 600_000) await rm(LOCK, { recursive: true, force: true });
      await new Promise((done) => setTimeout(done, 200));
    }
  }

  try {
    const build = () => spawnSync("cargo", ["build", "-p", "rupd", "-p", "rup", "-p", "terminal", "--features", "terminal/test-support"], { cwd: REPO, stdio: "inherit" });

    if (build().status !== 0 && build().status !== 0) throw new Error("cargo build of rupd, rup and the test core failed");
  } finally {
    await rm(LOCK, { recursive: true, force: true });
  }
};

/** Ends `child` and settles once it has exited, so a folder removed afterwards takes no more writes from it. */
const ended = (child: ChildProcess) =>
  child.exitCode !== null || child.signalCode !== null
    ? Promise.resolve()
    : new Promise<void>((done) => {
        child.once("exit", () => done());
        child.kill();
      });

/** A wait on a real Daemon reply outlasts a slow runner, so the default 1000 ms of `waitFor` and `findBy` never decides it. */
const DAEMON_WAIT_MS = 20_000;

type FixtureRuntime = { spawn: (command: string, args: string[], options: SpawnOptions) => ChildProcess; createServer: typeof createServer };

export const startRealDaemon = async (env: Record<string, string>, inBrowser = false, runtime: FixtureRuntime = { spawn, createServer }, fixture?: string): Promise<StartedDaemon> => {
  configure({ asyncUtilTimeout: DAEMON_WAIT_MS });
  await buildOnce();

  const dir = await mkdtemp(join(tmpdir(), "roundup-real-"));
  const dataDir = await mkdtemp(join(resolve(tmpdir()), "roundup-real-data-"));
  const socket = join(dir, "rupd.sock");
  const sidecar = join(dataDir, "sidecar");
  const bundled = spawnSync("bash", [join(REPO, "tools/sidecar/bundle.sh"), sidecar, "--local-node"], { stdio: "inherit" });

  if (bundled.status !== 0) {
    await rm(dataDir, { recursive: true, force: true });
    await rm(dir, { recursive: true, force: true });
    throw new Error("fixture sidecar is incomplete");
  }

  let model: Model | undefined;
  let release: (() => Promise<void>) | undefined;
  let daemon: ChildProcess | undefined;
  let server: ViteDevServer | undefined;
  let frontend: AppServer | undefined;
  let cacheDir: string | undefined;
  let stopped: Promise<void> | undefined;

  const stop = () =>
    (stopped ??= (async () => {
      if (daemon) await ended(daemon);
      await server?.close();
      await frontend?.close();
      await model?.stop();
      await release?.();

      for (const folder of [cacheDir, dataDir, dir]) if (folder) await rm(folder, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
    })());

  let launch = {};

  const start = async () => {
    const child = runtime.spawn(join(REPO, "target/debug/rupd"), [dir, "--attached"], {
      env: {
        // Nothing of the user's live roundup (terminal host, Daemon, data, Agent) reaches a test Daemon.
        ...Object.fromEntries(Object.entries(process.env).filter(([name]) => !/^(HC|ROUNDUP|RUPD)_/.test(name))),
        RUPD_CORE_SESSION: `t${basename(dir).slice(-6)}`,
        RUPD_SOCKET: socket,
        CLAUDE_CONFIG_DIR: join(dir, "claude-config"),
        ROUNDUP_SIDECAR_DIR: sidecar,
        ROUNDUP_RUP_BIN: join(REPO, "target/debug/rup"),
        ROUNDUP_CLAUDE_BIN: join(REPO, "crates/rup/tests/e2e/fake_claude.py"),
        ...launch,
        ...env,
        ROUNDUP_DATA_DIR: dataDir,
      },
      stdio: ["pipe", "pipe", "pipe"],
    });

    daemon = child;
    // A Daemon that exits at once closes its stdin; the wait below reports that exit.
    child.stdin!.on("error", () => {});
    await new Promise<void>((serving, fail) => {
      child.stderr!.on("data", (chunk: Buffer) => chunk.toString().includes("serving") && serving());
      child.on("exit", () => fail(new Error("rupd exited before serving")));
    });
  };

  let base: string;

  try {
    if (fixture) {
      release = await takeSlot();
      model = await startModel(fixture);
      await mkdir(join(dir, "home"));
      await configureClaude(join(dir, "claude-config"), dir);
      launch = { ROUNDUP_CLAUDE_BIN: await routedClaude(dir, model.url), HOME: join(dir, "home"), CLAUDE_CODE_OAUTH_TOKEN: "" };
    }

    await start();

    // Reuse the compiled App; /__daemon/ stays on this Project's private server.
    if (inBrowser) frontend = await appServer();

    // Its own cache: servers sharing node_modules/.vite/deps delete one another's on start.
    cacheDir = await mkdtemp(join(tmpdir(), "vite-cache-"));

    server = await runtime.createServer({
      configFile: join(process.cwd(), "vite.config.ts"),
      root: process.cwd(),
      cacheDir,
      logLevel: "silent",
      plugins: [realDaemon({ project: dir, socket })],
      server: { host: "127.0.0.1", port: 0, proxy: frontend ? { "^(?!/__daemon(?:/|$))": { target: frontend.resolvedUrls.local[0]!, timeout: 20_000, proxyTimeout: 20_000 } } : {} },
      // Browser modules are bundled by the shared App server, not this private relay.
      optimizeDeps: { noDiscovery: true, include: [] },
    });

    await server.listen();

    base = server.resolvedUrls!.local[0]!.replace(/\/$/, "");
    await served(base);
  } catch (error) {
    await stop();
    throw error;
  }

  return {
    get daemon() {
      return daemon!;
    },
    dir,
    socket,
    dataDir,
    base,
    model,
    restart: async () => {
      await ended(daemon!);
      await start();
    },
    stop,
  };
};

export const startWorktreeProject = async (files: Record<string, string>, env: Record<string, string>, inBrowser = false): Promise<StartedDaemon> => {
  const real = await startRealDaemon(env, inBrowser);
  const execute = promisify(execFile);
  const git = (...args: string[]) => execute("git", ["-C", real.dir, ...args], { timeout: 30_000 });

  try {
    await git("init", "-b", "main");
    await git("config", "user.name", "Worktree observer");
    await git("config", "user.email", "observer@example.test");

    for (const [name, text] of Object.entries(files)) await writeFile(join(real.dir, name), text);
    await git("add", "--", ...Object.keys(files));
    await git("commit", "-m", "base");
    await createServedApp(real.base).rpc("project.setWorktrees", { on: true, check: "true", project: null });

    return real;
  } catch (error) {
    await real.stop();
    throw error;
  }
};

export const withProject = async (observe: (real: StartedDaemon) => Promise<void>, inBrowser = true, env: Record<string, string> = {}): Promise<void> => {
  const real = await startRealDaemon(env, inBrowser);

  try {
    await observe(real);
  } finally {
    await real.stop();
  }
};

export const realBrowserTest = test.extend<{ real: StartedDaemon }>({
  real: async ({}, use) => {
    const real = await startRealDaemon({}, true);

    try {
      await use(real);
    } finally {
      await real.stop();
    }
  },
});

export const withProjectPair = async (observe: (first: StartedDaemon, second: StartedDaemon) => Promise<void>, inBrowser = true): Promise<void> => {
  await withProject(first => withProject(second => observe(first, second), inBrowser), inBrowser);
};
