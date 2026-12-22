import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createServer } from "vite";
import type { ViteDevServer } from "vite";

/** `resolvedUrls.local[0]` is the server's origin, with a trailing slash. */
export type AppServer = { resolvedUrls: { local: string[] }; close(): Promise<void> };

export const SHARED_APP_SERVER = "ROUNDUP_APP_SERVER";

/** Compile the App before a browser's readiness bound starts. */
export const warmApp = async (server: ViteDevServer): Promise<void> => {
  await server.warmupRequest("/src/testing/harness.tsx");
  await server.waitForRequestsIdle();
};

/** A cache of its own: servers sharing a cache delete one another's bundled dependencies. */
export const startAppServer = async ({ root = process.cwd() }: { root?: string } = {}): Promise<AppServer> => {
  const cacheDir = mkdtempSync(join(tmpdir(), "vite-cache-"));

  // `@solidjs/testing-library` is imported only by the keyboard observer's page; bundling it up front keeps its first load from reloading the page.
  const server = await createServer({ root, cacheDir, server: { port: 0, strictPort: false, hmr: false, host: "127.0.0.1" }, logLevel: "silent", resolve: { alias: { "p-retry": join(root, "src/testing/immediateRetry.ts") } }, optimizeDeps: { include: ["@solidjs/testing-library"] } });

  await server.listen();
  await warmApp(server);

  return {
    resolvedUrls: { local: server.resolvedUrls?.local ?? [] },
    close: async () => {
      await server.close();

      try {
        rmSync(cacheDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
      } catch {
        // vite's dep optimizer may still be writing into its temp cache; the OS clears /tmp
      }
    },
  };
};

/** Under Vitest every file shares one server: one each transformed the same 500 modules again, about 10 s of a CI runner's CPU per file. */
export const appServer = async ({ root = process.cwd() }: { root?: string } = {}): Promise<AppServer> => {
  const shared = process.env[SHARED_APP_SERVER];

  if (shared === undefined) return startAppServer({ root });

  // SAFETY: `globalAppServer` writes this value as `{ root, origin }`.
  const served = JSON.parse(shared) as { root: string; origin: string };

  if (served.root !== root) return startAppServer({ root });

  return { resolvedUrls: { local: [served.origin] }, close: async () => {} };
};
