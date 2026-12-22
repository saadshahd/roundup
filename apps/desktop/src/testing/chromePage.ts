import { createRequire } from "node:module";
import { spawn } from "node:child_process";
import type { ChildProcess } from "node:child_process";
import { createReadStream, existsSync, mkdtempSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { finished } from "node:stream/promises";
import { appServer } from "./appServer.ts";

const native = join(createRequire(import.meta.url).resolve("agent-browser/package.json"), "..", "bin", `agent-browser-${process.platform}-${process.arch}${process.platform === "win32" ? ".exe" : ""}`);

export const agentBrowserExecutable = existsSync(native) ? native : "agent-browser";


export const headlessChromeArgs = ["--headless=new", "--no-sandbox", "--disable-gpu", "--use-mock-keychain", "--password-store=basic", "--remote-debugging-pipe", "--no-first-run"];

export const chromePath = (): string | undefined => {
  const root = process.env["PLAYWRIGHT_BROWSERS_PATH"] ?? "/opt/pw-browsers";

  const bundled = existsSync(root)
    ? readdirSync(root)
        .filter((name) => /^chromium-\d+$/.test(name))
        .flatMap((name) => ["chrome-linux/chrome", "chrome-linux64/chrome", "chrome-mac/Chromium.app/Contents/MacOS/Chromium"].map((sub) => join(root, name, sub)))
    : [];

  return [process.env["CHROME_PATH"], ...bundled, "/opt/google/chrome/chrome", "/usr/bin/google-chrome", "/usr/bin/chromium"].find((path) => path !== undefined && existsSync(path));
};

type Json = string | number | boolean | null | readonly Json[] | { readonly [name: string]: Json };

type Reply = { id?: number; result?: unknown; error?: { message: string }; method?: string; params?: { name?: string; loaderId?: string } };

type Eval<T> = { result: { value: T }; exceptionDetails?: { text: string; exception?: { description: string } } };

export const FULLSCREEN = { width: 1512, height: 950 } as const;

export type ChromePage = {
  load(path: string, width?: number, height?: number): Promise<void>;
  resize(width: number, height: number): Promise<void>;
  scheme(name: "light" | "dark", contrast?: "more", reduced?: "motion" | "transparency"): Promise<void>;
  call<T>(declaration: string, ...args: Json[]): Promise<T>;
  until(predicate: string, ms?: number): Promise<void>;
  hover(x: number, y: number): Promise<void>;
  wheel(x: number, y: number, deltaY: number): Promise<void>;
  pointer(type: "down" | "move" | "up", x: number, y: number): Promise<void>;
  click(x: number, y: number): Promise<void>;
  doubleClick(x: number, y: number): Promise<void>;
  down(x: number, y: number): Promise<void>;
  release(x: number, y: number): Promise<void>;
  press(key: string, code: string, modifiers?: number): Promise<void>;
  key(type: "down" | "up", key: string, code: string): Promise<void>;
  shot(): Promise<string>;
  close(): Promise<void>;
};

export const openPage = async (
  found: string,
  { root = process.cwd(), clock, beforeLoad, replyMs = 20_000, startupMs = 60_000, observe }: { root?: string; clock?: number; beforeLoad?: string; replyMs?: number; startupMs?: number; observe?: (stage: string, elapsedMs: number) => void } = {},
): Promise<ChromePage> => {
  const startup = performance.now();
  let stage = "executable-reading";
  let ready = false;
  let buttonDown = false;

  const completed = (name: string) => {
    stage = name;
    observe?.(name, performance.now() - startup);
  };

  completed(stage);

  if (process.platform === "linux") {
    const executable = createReadStream(found, { highWaterMark: 4 * 1024 * 1024, signal: AbortSignal.timeout(startupMs) });

    executable.resume();

    try {
      await finished(executable);
    } catch (error) {
      throw new Error(`Chromium startup timed out or failed during ${stage}; limit=${startupMs} ms; elapsed=${performance.now() - startup} ms`, { cause: error });
    }
  }

  completed("executable-read");

  const server = await appServer({ root });

  completed("server-listening");

  const origin = (server.resolvedUrls?.local[0] ?? "").replace(/\/$/, "");
  const profile = mkdtempSync(join(tmpdir(), "chrome-page-"));

  const child: ChildProcess = spawn(
    found,
    [...headlessChromeArgs, "--enable-logging=stderr", "--v=1", `--user-data-dir=${profile}`, "about:blank"],
    {
      stdio: ["ignore", "ignore", "pipe", "pipe", "pipe"],
      env: {
        ...process.env,
        CHROME_CONFIG_HOME: profile,
        HOME: profile,
        XDG_CONFIG_HOME: join(profile, "config"),
        XDG_CACHE_HOME: join(profile, "cache"),
        DBUS_SESSION_BUS_ADDRESS: "disabled:",
        FONTCONFIG_FILE: undefined,
        FONTCONFIG_PATH: undefined,
        FONTCONFIG_SYSROOT: undefined,
      },
    },
  );

  completed("launched");

  let diagnostics = "";

  child.stderr?.on("data", (chunk: Buffer) => {
    diagnostics = (diagnostics + chunk.toString()).slice(-8192);
  });

  let next = 0;
  let buffer = "";
  let received = 0;
  let session = "";
  const waiting = new Map<number, (reply: Reply) => void>();
  const loaded = new Set<string>();
  const navigating = new Map<string, () => void>();
  let failure: string | undefined;
  let closing = false;

  const fail = (message: string) => {
    failure ??= message;

    for (const finish of waiting.values()) finish({ error: { message: failure } });
    waiting.clear();
  };

  for (const [index, name] of [[3, "request"], [4, "reply"]] as const) {
    const pipe = child.stdio[index];

    pipe?.on("error", (error: Error) => {
      if (!closing) fail(`DevTools ${name} pipe: ${error.message}`);
    });
    pipe?.on("close", () => {
      if (!closing) fail(`DevTools ${name} pipe closed before replying`);
    });
  }

  const threads = (): string => {
    if (process.platform !== "linux" || child.pid === undefined) return "unavailable on this host";

    const read = (path: string): string => {
      try {
        return readFileSync(path, "utf8").trim();
      } catch (error) {
        return `unavailable: ${String(error)}`;
      }
    };

    const pending = [String(child.pid)];
    const seen = new Set<string>();
    const captured: string[] = [];

    while (pending.length > 0 && seen.size < 32) {
      const pid = pending.shift();

      if (pid === undefined) break;

      if (seen.has(pid)) continue;

      seen.add(pid);

      const root = `/proc/${pid}/task`;

      captured.push(`process ${pid} memory mappings:\n${read(`/proc/${pid}/maps`)}`);

      try {
        const rows = readdirSync(root).slice(0, 128).map((id) => {
          const path = join(root, id);
          const status = read(join(path, "status"));
          const state = status.startsWith("unavailable:") ? status : status.split("\n").filter((line) => /^(Name|State):/.test(line)).join("; ");
          const children = read(join(path, "children"));

          if (!children.startsWith("unavailable:")) {
            for (const descendant of children.split(/\s+/).filter((value) => /^\d+$/.test(value))) {
              if (!seen.has(descendant) && pending.length < 32) pending.push(descendant);
            }
          }

          return `${id} ${state}; wchan=${read(join(path, "wchan"))}; syscall=${read(join(path, "syscall"))}; stat=${read(join(path, "stat"))}; children=${children}`;
        });

        captured.push(`process ${pid}:\n${rows.join("\n")}`);
      } catch (error) {
        captured.push(`process ${pid}: unavailable: ${String(error)}`);
      }
    }

    return captured.join("\n");
  };

  const send = <T>(method: string, params: Record<string, Json> = {}, sessionId?: string): Promise<T> => {
    if (failure !== undefined) return Promise.reject(new Error(`${method}: ${failure}`));

    const id = ++next;
    const started = ready ? performance.now() : startup;
    const limit = ready ? replyMs : startupMs;
    const budget = Math.max(0, limit - (performance.now() - started));

    return new Promise((resolve, reject) => {
      const timeout = setTimeout(() => {
        waiting.delete(id);
        reject(new Error(`${method} timed out after ${limit} ms; last completed stage=${stage}; elapsed=${performance.now() - started} ms; Chrome pid=${child.pid}, exit=${child.exitCode}, signal=${child.signalCode}, received=${received} bytes; stderr:\n${diagnostics}\nthreads:\n${threads()}`));
      }, budget);

      waiting.set(id, (reply) => {
        clearTimeout(timeout);

        if (reply.error) reject(new Error(`${method}: ${reply.error.message}`));
        else {
          // SAFETY: the caller names the result type it expects of this DevTools method.
          resolve(reply.result as T);
        }
      });
      // SAFETY: the child is spawned with a pipe at fd 3.
      (child.stdio[3] as NodeJS.WritableStream).write(`${JSON.stringify({ id, method, params, sessionId })}\0`);
    });
  };

  // SAFETY: the child is spawned with a pipe at fd 4.
  (child.stdio[4] as NodeJS.ReadableStream).on("data", (chunk: Buffer) => {
    received += chunk.length;
    buffer += chunk.toString();

    for (let end = buffer.indexOf("\0"); end >= 0; end = buffer.indexOf("\0")) {
      // SAFETY: Chrome writes one JSON message per NUL on its DevTools pipe.
      const reply = JSON.parse(buffer.slice(0, end)) as Reply;

      buffer = buffer.slice(end + 1);

      if (reply.id !== undefined) {
        const finish = waiting.get(reply.id);
        waiting.delete(reply.id);
        finish?.(reply);
      }

      if (reply.method === "Page.lifecycleEvent" && reply.params?.name === "DOMContentLoaded" && reply.params.loaderId) {
        const id = reply.params.loaderId;

        loaded.add(id);
        navigating.get(id)?.();
        navigating.delete(id);
      }
    }
  });

  child.once("exit", () => {
    fail("Chrome exited before replying");
  });

  const close = async () => {
    closing = true;

    const exited = child.exitCode !== null || child.signalCode !== null
      ? Promise.resolve()
      : new Promise((resolve) => child.once("exit", resolve));

    const fallback = setTimeout(() => child.kill("SIGKILL"), 5_000);

    child.kill("SIGTERM");
    await exited;
    clearTimeout(fallback);
    await server.close();

    try {
      rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
    } catch (error) {
      if (!(error instanceof Error) || !("code" in error) || error.code !== "ENOTEMPTY") throw error;
    }
  };

  let targetId = "";
  let media: { name: string; value: string }[] = [];

  const attach = async () => {
    session = (await send<{ sessionId: string }>("Target.attachToTarget", { targetId, flatten: true })).sessionId;
    await send("Page.enable", {}, session);
    await send("Page.setLifecycleEventsEnabled", { enabled: true }, session);
    await send("Runtime.enable", {}, session);
  };

  try {
    targetId = (await send<{ targetId: string }>("Target.createTarget", { url: "about:blank" })).targetId;
    completed("target-created");
    await attach();
    completed("page-ready");
    ready = true;
  } catch (error) {
    await close();
    throw error;
  }

  const call = async <T>(declaration: string, ...args: Json[]): Promise<T> => {
    const { result: page } = await send<{ result: { objectId: string } }>("Runtime.evaluate", { expression: "globalThis" }, session);

    const out = await send<Eval<T>>(
      "Runtime.callFunctionOn",
      { objectId: page.objectId, functionDeclaration: declaration, arguments: args.map((value) => ({ value })), returnByValue: true, awaitPromise: true },
      session,
    );

    if (out.exceptionDetails) throw new Error(out.exceptionDetails.exception?.description ?? out.exceptionDetails.text);

    return out.result.value;
  };

  const until = async (predicate: string, ms = 15_000) => {
    const stop = Date.now() + ms;

    while (!(await call<boolean>(predicate))) {
      if (Date.now() > stop) throw new Error(`never became true: ${predicate}`);

      await new Promise((resolve) => setTimeout(resolve, 20));
    }
  };

  return {
    call,
    until,
    resize: async (width, height) => {
      await send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false }, session);
    },
    scheme: async (scheme, contrast, reduced) => {
      media = [{ name: "prefers-color-scheme", value: scheme }, ...(contrast ? [{ name: "prefers-contrast", value: contrast }] : []), ...(reduced ? [{ name: `prefers-reduced-${reduced}`, value: "reduce" }] : [])];

      await send("Emulation.setEmulatedMedia", { features: media }, session);
    },
    hover: async (x, y) => {
      await send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y }, session);
    },
    wheel: async (x, y, deltaY) => {
      await send("Input.dispatchMouseEvent", { type: "mouseWheel", x, y, deltaX: 0, deltaY }, session);
    },
    pointer: async (type, x, y) => {
      if (type !== "move") buttonDown = type === "down";

      await send("Input.dispatchMouseEvent", { type: { down: "mousePressed", move: "mouseMoved", up: "mouseReleased" }[type], x, y, button: type === "move" && !buttonDown ? "none" : "left", buttons: type === "down" || (type === "move" && buttonDown) ? 1 : 0, clickCount: type === "move" ? 0 : 1 }, session);
    },
    click: async (x, y) => {
      await send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y }, session);
      await send("Input.dispatchMouseEvent", { type: "mousePressed", x, y, button: "left", clickCount: 1 }, session);
      await send("Input.dispatchMouseEvent", { type: "mouseReleased", x, y, button: "left", clickCount: 1 }, session);
    },
    doubleClick: async (x, y) => {
      await send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y }, session);

      for (const clickCount of [1, 2]) {
        await send("Input.dispatchMouseEvent", { type: "mousePressed", x, y, button: "left", clickCount }, session);
        await send("Input.dispatchMouseEvent", { type: "mouseReleased", x, y, button: "left", clickCount }, session);
      }
    },
    down: async (x, y) => {
      await send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y }, session);
      await send("Input.dispatchMouseEvent", { type: "mousePressed", x, y, button: "left", buttons: 1, clickCount: 1 }, session);
      buttonDown = true;
    },
    release: async (x, y) => {
      buttonDown = false;
      await send("Input.dispatchMouseEvent", { type: "mouseReleased", x, y, button: "left", clickCount: 1 }, session);
    },
    press: async (key, code, modifiers = 0) => {
      const text = key === "Enter" ? "\r" : key.length === 1 ? key : undefined;

      const type = text === undefined ? "rawKeyDown" : "keyDown";

      await send("Input.dispatchKeyEvent", text === undefined ? { type, key, code, modifiers } : { type, key, code, text, modifiers }, session);
      await send("Input.dispatchKeyEvent", { type: "keyUp", key, code, modifiers }, session);
    },
    key: async (type, key, code) => {
      const text = key === "Enter" ? "\r" : key.length === 1 ? key : undefined;
      const eventType = type === "up" ? "keyUp" : text === undefined ? "rawKeyDown" : "keyDown";

      if (type === "down" && text !== undefined) await send("Input.dispatchKeyEvent", { type: eventType, key, code, text }, session);
      else await send("Input.dispatchKeyEvent", { type: eventType, key, code }, session);
    },
    shot: async () => (await send<{ data: string }>("Page.captureScreenshot", { format: "png" }, session)).data,
    load: async (path, width = FULLSCREEN.width, height = FULLSCREEN.height) => {
      await send("Target.closeTarget", { targetId });
      targetId = (await send<{ targetId: string }>("Target.createTarget", { url: "about:blank" })).targetId;
      await attach();

      if (beforeLoad !== undefined) await send("Page.addScriptToEvaluateOnNewDocument", { source: beforeLoad }, session);

      if (clock !== undefined) await send("Page.addScriptToEvaluateOnNewDocument", { source: `Date.now = () => ${clock};` }, session);
      await send("Emulation.setEmulatedMedia", { features: media }, session);
      await send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false }, session);
      loaded.clear();
      const navigation = await send<{ loaderId?: string; errorText?: string }>("Page.navigate", { url: path.startsWith("http") ? path : `${origin}${path}` }, session);

      if (navigation.errorText) throw new Error(navigation.errorText);

      if (navigation.loaderId && !loaded.has(navigation.loaderId)) {
        const id = navigation.loaderId;

        await new Promise<void>((resolve) => navigating.set(id, resolve));
      }
    },
    close,
  };
};
