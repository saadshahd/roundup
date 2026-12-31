import { readFileSync } from "node:fs";
import { join } from "node:path";
import type { Panel } from "@contracts/extension/Panel";
import { webkit, type Browser } from "playwright";
import { afterAll, beforeAll, expect, it } from "vitest";
import { appServer, type AppServer } from "../testing/appServer";

let server: AppServer;

let engine: Browser;

beforeAll(async () => {
  server = await appServer();
  engine = await webkit.launch();
}, 90_000);

afterAll(async () => {
  await engine?.close();
  await server?.close();
});

const panels = JSON.parse(readFileSync(join(__dirname, "../../../../extensions/hum/test/panels.json"), "utf8"));

// SAFETY: the file is the panels hum's own tests write; a missing Save or split fails the test below.
const editor = (panels as Panel[]).find(panel =>
  panel.elements["save"]?.kind === "button" && panel.elements["save"].off === false && Object.values(panel.elements).some(element => element?.kind === "split")) ?? null;

const fillAndAccent = (button: Element) => {
  const probe = button.ownerDocument.createElement("i");

  probe.style.backgroundColor = "var(--accent)";
  button.after(probe);

  const colors = [getComputedStyle(button).backgroundColor, getComputedStyle(probe).backgroundColor];

  probe.remove();

  return colors;
};

it("hu235_an_on_save_has_the_bright_accent_in_dark", async () => {
  const page = await engine.newPage({ colorScheme: "dark" });

  await page.goto(new URL("/harness.html", server.resolvedUrls.local[0]).href);
  await page.waitForFunction(() => window.__fake !== undefined);
  await page.evaluate(panel => {
    const fake = window.__fake;

    fake.app.handlers["rail.tree"] = () => [
      { id: "ext:/hum", name: "hum", parent: null, order: 0, kind: "extension", state: "running", health: null, panel: true },
    ];
    fake.app.handlers["panel.read"] = () => ({ dir: "/hum", render: "r1", panel });
    fake.app.emit({ name: "rail.changed", actor: { kind: "user", id: "user", parent: null } });
  }, editor);
  await page.getByText("Hum", { exact: true }).first().click();

  const save = page.getByRole("button", { name: "Save", exact: true });

  const [fill, accent] = await save.evaluate(fillAndAccent);

  // oxlint-disable-next-line anti-slop/no-new-web-assertions -- HU235 names the Save fill as its guard: a neighbour's sheet has outranked it twice
  expect(fill).toBe(accent);
  await save.hover();

  const [hovered] = await save.evaluate(fillAndAccent);

  // oxlint-disable-next-line anti-slop/no-new-web-assertions -- HU235 names the Save fill as its guard: a neighbour's sheet has outranked it twice
  expect(hovered).toBe(accent);
}, 60_000);
