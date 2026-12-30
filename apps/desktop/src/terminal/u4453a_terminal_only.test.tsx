import { agent, door, workstream } from "../testing/nodes";
import { cleanup, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { mountCentre } from "../testing/centreFixture";

afterEach(() => { cleanup(); localStorage.clear(); sessionStorage.clear(); });

it.each(["agent", "door", "workstream"])("u4453a_agent_view_mounts_only_the_terminal: %s", async kind => {
  const tree = [workstream("home"), agent("a0", "needs-you", "ready", { parent: "home" }), door("running", "working", "Working")];
  const selected = kind === "agent" ? "a0" : kind === "door" ? "running" : "home";
  const { container, emulators } = await mountCentre(tree, { select: selected });
  const shown = kind === "workstream" ? [] : [kind === "agent" ? "t-a0" : "t-running"];

  await waitFor(() => expect([...emulators.keys()]).toEqual(shown));

  for (const id of shown) expect(container.querySelector(".centre")!.contains(emulators.get(id)!.host)).toBe(true);
});

it.skipIf(!process.env.ROUNDUP_CAPTURES?.includes("U4453a"))("u4453a_rendered_terminal_only", async () => {
  const { mkdirSync, writeFileSync } = await import("node:fs");
  const { join } = await import("node:path");
  const { captureDir } = await import("../testing/captures");
  const { openLane } = await import("../todos/laneBrowser");
  const { startAppServer } = await import("../testing/appServer");
  const baseline = process.env.ROUNDUP_BASELINE_ROOT ? await startAppServer({ root: process.env.ROUNDUP_BASELINE_ROOT }) : null;
  const page = await openLane(1512, "dark", "u4453");
  const origin = await page.evaluate<string>("location.origin");

  try {
    for (const [side, url] of [...(baseline ? [["base", baseline.resolvedUrls.local[0]]] : []), ["head", origin]]) {
      for (const seed of ["agents-10", "door-stopped", "tree-40", "empty-project"]) {
        await page.evaluate("localStorage.clear()");
        await page.browser("open", new URL(`/harness.html?seed=${seed}`, url).href);
        await page.until("!!window.__fake && !!window.__select");

        if (seed !== "empty-project") {
          await page.evaluate("(async () => { const id = document.querySelector('.rail-row[data-id]').dataset.id; await window.__fake.app.rpc('rail.rename', {id, name: 'An Agent with a sixty character name to test the full Rail width'}); return true; })()");
          await page.browser("click", ".rail-row[data-id]");
          await page.until("!!document.querySelector('.pane-screen')");
        }

        await page.evaluate("document.fonts.ready.then(() => true)");

        for (const id of ["U4453a", "U4453b"]) {
          const output = join(captureDir(id)!, side!);
          mkdirSync(output, { recursive: true });
          writeFileSync(join(output, `${seed}.checks.json`), JSON.stringify(await page.evaluate("window.__checks()")) + "\n");
          await page.browser("screenshot", join(output, `${seed}.png`));
        }

        if (side === "head" && seed !== "empty-project") {
          await page.browser("press", "Meta+k");
          await page.until("!!document.querySelector('.hint-line.leader')");
          await page.browser("press", "a");
          await page.until("!!document.querySelector('.ask-input')");
          await page.capture("U4453b", `${seed}-returned`);
        }
      }
    }
  } finally {
    await page.close();
    await baseline?.close();
  }
}, 180_000);
