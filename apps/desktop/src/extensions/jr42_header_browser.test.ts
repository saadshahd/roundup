import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { afterAll, beforeAll, expect, it } from "vitest";
import { chromePath, openPage } from "../testing/chromePage";
import type { ChromePage } from "../testing/chromePage";
import { columnFit, lineFit } from "../testing/rowFit";

type Wire = Parameters<ChromePage["call"]>[1];

const found = chromePath();

const kept: Wire[] = JSON.parse(readFileSync(resolve(process.cwd(), "../../extensions/jira/test/panels.json"), "utf8"));

const [, , board, backlog] = kept;

let page: ChromePage;

beforeAll(async () => { if (found) page = await openPage(found); }, 90_000);

afterAll(async () => { await page?.close(); });

const show = async (panel: Wire, part: string) => {
  await page.call(`(panel) => {
    const { handlers, emit } = window.__fake.app;
    handlers["rail.tree"] = () => [{ id: "ext:/jira", name: "jira", parent: null, order: 0, kind: "extension", state: "running", health: null, panel: true }];
    handlers["panel.read"] = () => ({ dir: "/jira", render: "r" + Math.random(), panel });
    handlers["action.list"] = () => [];
    const actor = { kind: "user", id: "user", parent: null };
    emit({ name: "rail.changed", actor });
    emit({ name: "panel.changed", actor, data: { dir: "/jira" } });
  }`, panel);
  await page.until(`() => Boolean(document.querySelector('.rail-row'))`);
  await page.call(`() => { if (!document.querySelector(".extension-panel")) document.querySelector(".rail-row").click(); }`);
  await page.until(`() => Boolean(document.querySelector("${part}"))`);
};

it.skipIf(!found)("jr42_the_header_is_one_row_and_backlog_columns_line_up", async () => {
  await page.scheme("dark");

  for (const [width, height] of [[1488, 900], [820, 700]] as const) {
    await page.load("/harness.html", width, height);
    await page.until(`() => Boolean(window.__fake)`);

    for (const [panel, part] of [[board, ".panel-columns"], [backlog, ".panel-rows"]] as const) {
      await show(panel ?? null, part);

      expect(await page.call<string[]>(`() => ${lineFit(".panel-header[data-lead]", ".panel-mark, .panel-header-title, .panel-segments, .panel-quiet", 52)}`)).toEqual([]);
    }

    expect(await page.call<string[]>(`() => ${columnFit(".panel-list-row", [".app-checkbox-box", ".panel-id", ".panel-row-name", ".panel-pill", ".panel-person"])}`)).toEqual([]);
  }
}, 60_000);
