import { spawnSync } from "node:child_process";
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { expect, it } from "vitest";

it("sb19_lint_rejects_an_excalidraw_handle_with_no_follow_place", () => {
  const root = resolve(import.meta.dirname, "../../../..");
  const temporary = mkdtempSync(join(tmpdir(), "sb19-"));

  const cases = [
    ["unfollowed.ts", "export const props = { excalidrawAPI: (api: { refresh(): void }) => api };\n", true],
    ["followed.ts", "import { followPlace } from \"../ui/followPlace\";\n\nexport const props = (host: HTMLElement) => ({ excalidrawAPI: (api: { refresh(): void }) => followPlace(host, () => api.refresh()) });\n", false],
  ] as const;

  try {
    for (const [file, code, flagged] of cases) {
      const folder = join(temporary, "apps/desktop/src/boards");

      mkdirSync(folder, { recursive: true });
      writeFileSync(join(folder, file), code);

      const result = spawnSync(join(root, "node_modules/.bin/oxlint"), ["--config", join(root, ".oxlintrc.json"), join(folder, file)], { cwd: root, encoding: "utf8" });

      expect(result.stdout.includes("require-canvas-follow-place"), result.stdout + result.stderr).toBe(flagged);
    }
  } finally {
    rmSync(temporary, { recursive: true, force: true });
  }
});
