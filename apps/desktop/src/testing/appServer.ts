import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createServer } from "vite";
import type { ViteDevServer } from "vite";

export type AppServer = { resolvedUrls: { local: string[] }; close(): Promise<void> };

export const SHARED_APP_SERVER = "ROUNDUP_APP_SERVER";

export const warmApp = async (server: ViteDevServer): Promise<void> => {
  await server.warmupRequest("/src/testing/harness.tsx");
  await server.waitForRequestsIdle();
};

export const startAppServer = async ({ root = process.cwd() }: { root?: string } = {}): Promise<AppServer> => {
  const cacheDir = mkdtempSync(join(tmpdir(), "vite-cache-"));

  const server = await createServer({ root, cacheDir, server: { port: 0, strictPort: false, hmr: false, host: "127.0.0.1" }, logLevel: "silent", resolve: { alias: { "p-retry": join(root, "src/testing/immediateRetry.ts") } }, optimizeDeps: { include: ["@solidjs/testing-library"] } });

  await server.listen();
  await warmApp(server);

  return {
    resolvedUrls: { local: server.resolvedUrls?.local ?? [] },
    close: async () => {
      await server.close();

      try {
        rmSync(cacheDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
      } catch {}
    },
  };
};

export const appServer = async ({ root = process.cwd() }: { root?: string } = {}): Promise<AppServer> => {
  const shared = process.env[SHARED_APP_SERVER];

  if (shared === undefined) return startAppServer({ root });

  // SAFETY: `globalAppServer` writes this value as `{ root, origin }`.
  const served = JSON.parse(shared) as { root: string; origin: string };

  if (served.root !== root) return startAppServer({ root });

  return { resolvedUrls: { local: [served.origin] }, close: async () => {} };
};
